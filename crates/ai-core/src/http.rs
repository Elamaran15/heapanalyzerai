//! The one place that sends AI HTTP. Offline gate, no redirects, no proxy for loopback.
use crate::AiError;
use crate::conn::{Connection, Kind};
use crate::wire::{self, Answer, Req};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MAX_OK: u64 = 4 * 1024 * 1024;
const MAX_ERR: u64 = 16 * 1024;

/// `on_progress` gets the answer's character count so far while a streamed answer arrives;
/// `cancel` is checked between stream lines.
pub fn send(
    conn: &Connection,
    key: Option<&str>,
    model: &str,
    r: &Req,
    cancel: &AtomicBool,
    on_progress: &dyn Fn(u64),
) -> Result<Answer, AiError> {
    let t = Duration::from_secs(120);
    send_with(conn, key, model, r, t, cancel, on_progress)
}

pub(crate) fn send_with(
    conn: &Connection,
    key: Option<&str>,
    model: &str,
    r: &Req,
    timeout: Duration,
    cancel: &AtomicBool,
    on_progress: &dyn Fn(u64),
) -> Result<Answer, AiError> {
    let url = conn
        .url()
        .ok_or_else(|| AiError::BadAnswer("The base URL is not a valid http(s) address.".into()))?;
    let host = conn.destination();
    let local = conn.is_local();
    if !local && !privacy::net_allowed() {
        return Err(AiError::Offline(host));
    }
    // Build the request URL from the same parse that decided locality.
    let endpoint = |suffix: &str| {
        let mut u = url.clone();
        let p = u.path().trim_end_matches('/').to_string();
        u.set_path(&format!("{p}{suffix}"));
        u
    };
    let mut b = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout);
    if local {
        b = b.no_proxy();
    }
    let client = b.build().map_err(|e| AiError::Network(e.to_string()))?;
    let req = match conn.kind {
        Kind::Anthropic => {
            let official = host == "api.anthropic.com";
            let mut q = client
                .post(endpoint("/v1/messages"))
                .header("anthropic-version", "2026-10-21")
                .json(&wire::anthropic_body(model, r, official));
            if let Some(k) = key {
                q = q.header("x-api-key", k);
            }
            if official {
                q = q.header("anthropic-beta", "server-side-fallback-2026-07-01");
            }
            q
        }
        Kind::OpenAi => {
            let mut q = client
                .post(endpoint("/chat/completions"))
                .json(&wire::openai_body(model, r));
            if let Some(k) = key {
                q = q.bearer_auth(k);
            }
            q
        }
        _ => return Err(AiError::BadAnswer("not an HTTP connection".into())),
    };
    let resp = req
        .send()
        .map_err(|e| AiError::Network(clean(&e.to_string())))?;
    let status = resp.status();
    if r.stream && status.is_success() {
        return read_stream(resp, conn.kind == Kind::Anthropic, cancel, on_progress);
    }
    let cap = if status.is_success() { MAX_OK } else { MAX_ERR };
    let mut raw = Vec::new();
    resp.take(cap + 1)
        .read_to_end(&mut raw)
        .map_err(|e| AiError::Network(clean(&e.to_string())))?;
    if raw.len() as u64 > cap {
        if status.is_success() {
            return Err(AiError::BadAnswer("The reply was too large.".into()));
        }
        raw.truncate(cap as usize); // keep the status; the message just loses its tail
    }
    let body = String::from_utf8_lossy(&raw).into_owned();
    if !status.is_success() {
        return Err(AiError::Http {
            status: status.as_u16(),
            message: error_message(&body),
        });
    }
    match conn.kind {
        Kind::Anthropic => wire::parse_anthropic(&body),
        _ => wire::parse_openai(&body),
    }
}

/// Read an SSE body line by line (bounded by MAX_OK), reporting progress every 256+ chars.
fn read_stream(
    resp: reqwest::blocking::Response,
    anthropic: bool,
    cancel: &AtomicBool,
    on_progress: &dyn Fn(u64),
) -> Result<Answer, AiError> {
    let mut sse = if anthropic {
        wire::Sse::anthropic()
    } else {
        wire::Sse::openai()
    };
    let mut rd = BufReader::new(resp.take(MAX_OK + 1));
    let (mut total, mut reported) = (0u64, 0u64);
    let mut line = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }
        line.clear();
        // A read error (timeout, reset) is a network failure, not a model cut-off.
        let n = rd
            .read_until(b'\n', &mut line)
            .map_err(|e| AiError::Network(clean(&e.to_string())))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_OK {
            return Err(AiError::BadAnswer("The reply was too large.".into()));
        }
        sse.push_line(&String::from_utf8_lossy(&line));
        let c = sse.chars();
        if c >= reported + 256 {
            reported = c;
            on_progress(c);
        }
    }
    sse.finish()
}

/// Provider text is untrusted: strip controls and bidi, cap at 300 chars.
fn clean(s: &str) -> String {
    privacy::egress::clean(s, 300)
}

fn error_message(body: &str) -> String {
    let m = serde_json::from_str::<Value>(body).ok().and_then(|v| {
        let e = &v["error"];
        e["message"]
            .as_str()
            .or(e.as_str())
            .or(v["message"].as_str())
            .map(String::from)
    });
    clean(&m.unwrap_or_else(|| body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conn::defaults;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Read one request fully (headers + declared body), then write `reply`.
    fn answer(mut s: std::net::TcpStream, reply: &str) {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let Ok(n) = s.read(&mut chunk) else { return };
            if n == 0 {
                return;
            }
            buf.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buf).to_lowercase();
            if let Some(h) = text.find("\r\n\r\n") {
                let len = text[..h]
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if buf.len() >= h + 4 + len {
                    break;
                }
            }
        }
        let _ = s.write_all(reply.as_bytes());
    }

    fn serve(reply: String) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            if let Ok((s, _)) = l.accept() {
                answer(s, &reply);
            }
        });
        url
    }

    fn http(status: &str, extra: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn req() -> Req {
        Req {
            system: "s".into(),
            user: "u".into(),
            schema: None,
            max_tokens: 8,
            tool_probe: false,
            stream: false,
        }
    }

    fn at(url: String) -> Connection {
        Connection {
            base_url: url,
            ..defaults(Kind::OpenAi)
        }
    }

    #[test]
    fn streamed_anthropic_answer_with_progress() {
        let no = AtomicBool::new(false);
        let chunk = "y".repeat(300);
        let ev = |t: &str| {
            format!(
                "event: content_block_delta\ndata: {{\"type\":\"content_block_delta\",\"delta\":{{\"type\":\"text_delta\",\"text\":\"{t}\"}}}}\n\n"
            )
        };
        let body = format!(
            "data: {{\"type\":\"message_start\",\"message\":{{\"usage\":{{\"input_tokens\":4}}}}}}\n\n{}junk\n\n{}data: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"end_turn\"}},\"usage\":{{\"output_tokens\":9}}}}\n\ndata: {{\"type\":\"message_stop\"}}\n\n",
            ev(&chunk),
            ev("end")
        );
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
        );
        let c = Connection {
            base_url: serve(reply),
            ..defaults(Kind::Anthropic)
        };
        let seen = std::cell::RefCell::new(Vec::new());
        let mut r = req();
        r.stream = true;
        let a = send(&c, None, "m", &r, &no, &|n| seen.borrow_mut().push(n)).unwrap();
        assert_eq!(a.text, format!("{chunk}end"));
        assert_eq!((a.tokens_in, a.tokens_out), (4, 9));
        assert_eq!(*seen.borrow(), vec![300]);

        // A stream that just stops (no message_stop) is an error, not a panic.
        let cut = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{}",
            ev("partial")
        );
        let c = Connection {
            base_url: serve(cut),
            ..defaults(Kind::Anthropic)
        };
        assert!(matches!(
            send(&c, None, "m", &r, &no, &|_| {}),
            Err(AiError::BadAnswer(_))
        ));
    }

    #[test]
    fn stream_read_error_is_network_and_cancel_stops_it() {
        let no = AtomicBool::new(false);
        let mut r = req();
        r.stream = true;
        let delta = |t: &str| {
            format!(
                "data: {{\"type\":\"content_block_delta\",\"delta\":{{\"type\":\"text_delta\",\"text\":\"{t}\"}}}}\n\n"
            )
        };
        // The socket closes mid-line, short of the declared length: a read error, not a cut-off.
        let short = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n{}data: {{\"ty",
            delta("a")
        );
        let c = Connection {
            base_url: serve(short),
            ..defaults(Kind::Anthropic)
        };
        assert!(matches!(
            send(&c, None, "m", &r, &no, &|_| {}),
            Err(AiError::Network(_))
        ));

        let body = format!(
            "{}{}data: {{\"type\":\"message_stop\"}}\n\n",
            delta(&"y".repeat(300)),
            delta("z")
        );
        let c = Connection {
            base_url: serve(format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{body}"
            )),
            ..defaults(Kind::Anthropic)
        };
        let cancel = AtomicBool::new(false);
        let got = send(&c, None, "m", &r, &cancel, &|_| {
            cancel.store(true, Ordering::Relaxed)
        });
        assert!(matches!(got, Err(AiError::Cancelled)), "{got:?}");
    }

    // Env vars are process-global: every env-dependent check lives in this one test.
    #[test]
    fn gate_local_and_redirect() {
        let no = AtomicBool::new(false);
        let d = std::env::temp_dir().join(format!("ai-http-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        unsafe { std::env::set_var("HEAPAI_DATA_DIR", &d) };

        unsafe { std::env::set_var("HTTPS_PROXY", "http://127.0.0.1:9") };
        let t = std::time::Instant::now();
        let e = send_with(
            &at("https://203.0.113.1".into()),
            Some("k"),
            "m",
            &req(),
            Duration::from_secs(1),
            &no,
            &|_| {},
        )
        .unwrap_err();
        assert!(matches!(e, AiError::Offline(_)), "{e}");
        assert!(e.to_string().contains("Offline mode is on"));
        assert!(t.elapsed() < Duration::from_millis(900));

        let ok = r#"{"choices":[{"message":{"content":"hello"}}],"usage":{"prompt_tokens":1,"completion_tokens":2}}"#;
        let a = send(
            &at(serve(http("200 OK", "", ok))),
            None,
            "m",
            &req(),
            &no,
            &|_| {},
        )
        .unwrap();
        assert_eq!((a.text.as_str(), a.tokens_out), ("hello", 2));

        let redir = at(serve(http(
            "302 Found",
            "Location: https://example.com\r\n",
            "",
        )));
        assert!(matches!(
            send(&redir, None, "m", &req(), &no, &|_| {}),
            Err(AiError::Http { status: 302, .. })
        ));

        let err = at(serve(http(
            "401 Unauthorized",
            "",
            "{\"error\":{\"message\":\"bad\\n key please\"}}",
        )));
        match send(&err, None, "m", &req(), &no, &|_| {}) {
            Err(AiError::Http {
                status: 401,
                message,
            }) => assert_eq!(message, "bad key please"),
            o => panic!("{o:?}"),
        }

        let ctl = at(serve(http(
            "500 Err",
            "",
            "{\"error\":{\"message\":\"a\\u001b[31mb\\u202Ec\"}}",
        )));
        match send(&ctl, None, "m", &req(), &no, &|_| {}) {
            Err(AiError::Http { message, .. }) => assert_eq!(message, "a[31mbc"),
            o => panic!("{o:?}"),
        }

        let big = at(serve(http("200 OK", "", &"x".repeat(4 * 1024 * 1024 + 10))));
        match send(&big, None, "m", &req(), &no, &|_| {}) {
            Err(AiError::BadAnswer(m)) => assert_eq!(m, "The reply was too large."),
            o => panic!("{o:?}"),
        }

        // A backslash makes the real host evil.com; it is remote, so offline mode refuses it.
        let sneaky = at(r"http://evil.com\@localhost".into());
        assert!(matches!(
            send(&sneaky, Some("k"), "m", &req(), &no, &|_| {}),
            Err(AiError::Offline(h)) if h == "evil.com"
        ));
        assert!(matches!(
            send(&at("file:///x".into()), None, "m", &req(), &no, &|_| {}),
            Err(AiError::BadAnswer(_))
        ));

        // probe: tool call, then a JSON answer -> Full
        let tool = r#"{"choices":[{"message":{"content":"","tool_calls":[{"id":"1"}]}}]}"#;
        let json = r#"{"choices":[{"message":{"content":"{\"ok\":true}"}}]}"#;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let replies = [http("200 OK", "", tool), http("200 OK", "", json)];
        std::thread::spawn(move || {
            for r in replies {
                let Ok((s, _)) = l.accept() else { return };
                answer(s, &r);
            }
        });
        let (tier, _) = crate::probe::probe_api(&at(url), None);
        assert_eq!(tier, Some(crate::conn::Tier::Full));

        // A refused key or any HTTP error leaves the tier unknown, never "chat only".
        let refused = at(serve(http("401 Unauthorized", "", "{}")));
        let (tier, note) = crate::probe::probe_api(&refused, None);
        assert_eq!((tier, note.contains("key was refused")), (None, true));
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let replies = [http("400 Bad", "", "{}"), http("500 Err", "", "{}")];
        std::thread::spawn(move || {
            for r in replies {
                let Ok((s, _)) = l.accept() else { return };
                answer(s, &r);
            }
        });
        assert_eq!(crate::probe::probe_api(&at(url), None).0, None);
        let gone = at(format!("http://{}", {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap()
        }));
        assert_eq!(crate::probe::probe_api(&gone, None).0, None);

        // Offline (no settings here) also stops the agent CLIs, before anything is spawned.
        let cli = Connection {
            kind: Kind::ClaudeCode,
            ..defaults(Kind::ClaudeCode)
        };
        let never = std::path::Path::new("never-run.exe");
        let cancel = std::sync::atomic::AtomicBool::new(false);
        assert!(matches!(
            crate::ask(&cli, None, Some(never), "m", &req(), &cancel, &|_| {}),
            Err(AiError::Offline(_))
        ));
        let _ = std::fs::remove_dir_all(d);
    }
}
