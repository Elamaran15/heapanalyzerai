//! Request builders and response parsers for Anthropic Messages and OpenAI-compatible chat. Pure.
use crate::AiError;
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Req {
    pub system: String,
    pub user: String,
    pub schema: Option<Value>,
    pub max_tokens: u32,
    pub tool_probe: bool,
    /// Ask for a server-sent-event stream; parsed by `Sse`.
    pub stream: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub text: String,
    pub json: Option<Value>,
    pub tool_called: bool,
    pub tokens_in: u64,
    pub tokens_out: u64,
}

pub(crate) fn ping_params() -> Value {
    json!({"type":"object","properties":{"ok":{"type":"boolean"}},"required":["ok"],"additionalProperties":false})
}

pub fn anthropic_body(model: &str, r: &Req, official: bool) -> Value {
    let mut b = json!({
        "model": model,
        "max_tokens": r.max_tokens,
        "system": r.system,
        "messages": [{"role":"user","content": r.user}],
    });
    b["output_config"] = json!({});
    if let Some(s) = &r.schema {
        b["output_config"]["format"] = json!({"type": "json_schema", "schema": s});
    }
    // Only Anthropic's own API: gateways may reject these fields.
    if official {
        // The system prompt (playbook + evidence) repeats across chat turns on a dump: let it be cached.
        b["system"] =
            json!([{"type": "text", "text": r.system, "cache_control": {"type": "ephemeral"}}]);
        // Low effort keeps thinking from eating the answer's max_tokens.
        b["output_config"]["effort"] = json!("low");
        b["fallbacks"] = json!("default");
    }
    if r.tool_probe {
        b["tools"] = json!([{"name":"ping","description":"Call this to confirm tool use works.","strict":true,"input_schema": ping_params()}]);
        b["tool_choice"] = json!({"type":"auto"});
    }
    if r.stream {
        b["stream"] = json!(true);
    }
    b
}

pub fn openai_body(model: &str, r: &Req) -> Value {
    let mut system = r.system.clone();
    if let Some(s) = &r.schema {
        system.push_str(&format!(
            "\n\nReply with only one JSON object matching this JSON Schema: {s}"
        ));
    }
    let mut b = json!({
        "model": model,
        "max_tokens": r.max_tokens,
        "messages": [
            {"role":"system","content": system},
            {"role":"user","content": r.user},
        ],
    });
    if r.tool_probe {
        b["tools"] = json!([{"type":"function","function":{
            "name":"ping","description":"Call this to confirm tool use works.","strict":true,"parameters": ping_params()}}]);
    }
    if r.stream {
        b["stream"] = json!(true);
        b["stream_options"] = json!({"include_usage": true});
    }
    b
}

fn bad(e: impl std::fmt::Display) -> AiError {
    AiError::BadAnswer(e.to_string())
}

fn u(v: &Value) -> u64 {
    v.as_u64().unwrap_or(0)
}

pub fn parse_anthropic(body: &str) -> Result<Answer, AiError> {
    let v: Value = serde_json::from_str(body).map_err(bad)?;
    if v["stop_reason"] == "refusal" {
        return Err(AiError::Refused);
    }
    if v["stop_reason"] == "max_tokens" {
        return Err(AiError::CutOff {
            tokens_in: u(&v["usage"]["input_tokens"]),
            tokens_out: u(&v["usage"]["output_tokens"]),
        });
    }
    let blocks = v["content"]
        .as_array()
        .ok_or_else(|| bad("no content in the reply"))?;
    let text: String = blocks
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("");
    let json = serde_json::from_str::<Value>(text.trim())
        .ok()
        .or_else(|| first_json_object(&text));
    Ok(Answer {
        json,
        tool_called: blocks.iter().any(|b| b["type"] == "tool_use"),
        tokens_in: u(&v["usage"]["input_tokens"]),
        tokens_out: u(&v["usage"]["output_tokens"]),
        text,
    })
}

pub fn parse_openai(body: &str) -> Result<Answer, AiError> {
    let v: Value = serde_json::from_str(body).map_err(bad)?;
    let msg = &v["choices"][0]["message"];
    if !msg.is_object() {
        return Err(bad("no choices in the reply"));
    }
    if v["choices"][0]["finish_reason"] == "length" {
        return Err(AiError::CutOff {
            tokens_in: u(&v["usage"]["prompt_tokens"]),
            tokens_out: u(&v["usage"]["completion_tokens"]),
        });
    }
    let text = msg["content"].as_str().unwrap_or("").to_string();
    Ok(Answer {
        json: first_json_object(&text),
        tool_called: msg["tool_calls"].as_array().is_some_and(|a| !a.is_empty()),
        tokens_in: u(&v["usage"]["prompt_tokens"]),
        tokens_out: u(&v["usage"]["completion_tokens"]),
        text,
    })
}

/// Cap on streamed answer text (same as the non-streamed body cap).
const MAX_TEXT: usize = 4 * 1024 * 1024;

/// Accumulates one SSE answer line by line. Malformed lines are skipped, never fatal.
pub struct Sse {
    anthropic: bool,
    text: String,
    tokens_in: u64,
    tokens_out: u64,
    stop: String,
    done: bool,
    tool: bool,
    err: Option<String>,
}

impl Sse {
    pub fn anthropic() -> Self {
        Self::new(true)
    }

    pub fn openai() -> Self {
        Self::new(false)
    }

    fn new(anthropic: bool) -> Self {
        Sse {
            anthropic,
            text: String::new(),
            tokens_in: 0,
            tokens_out: 0,
            stop: String::new(),
            done: false,
            tool: false,
            err: None,
        }
    }

    /// Characters of answer text so far (for progress).
    pub fn chars(&self) -> u64 {
        self.text.chars().count() as u64
    }

    pub fn push_line(&mut self, line: &str) {
        let Some(data) = line.trim().strip_prefix("data:") else {
            return; // event:, comments, blanks
        };
        let data = data.trim();
        if data == "[DONE]" {
            self.done = true;
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return;
        };
        if self.anthropic {
            self.anthropic_event(&v);
        } else {
            self.openai_chunk(&v);
        }
    }

    fn add(&mut self, t: &str) {
        if self.text.len() + t.len() > MAX_TEXT {
            self.err = Some("The reply was too large.".into());
        } else {
            self.text.push_str(t);
        }
    }

    fn anthropic_event(&mut self, v: &Value) {
        match v["type"].as_str().unwrap_or("") {
            "message_start" => self.tokens_in = u(&v["message"]["usage"]["input_tokens"]),
            "content_block_start" => self.tool |= v["content_block"]["type"] == "tool_use",
            "content_block_delta" if v["delta"]["type"] == "text_delta" => {
                self.add(v["delta"]["text"].as_str().unwrap_or(""));
            }
            "message_delta" => {
                self.tokens_out = u(&v["usage"]["output_tokens"]);
                if let Some(s) = v["delta"]["stop_reason"].as_str() {
                    self.stop = s.into();
                }
            }
            "message_stop" => self.done = true,
            "error" => {
                let m = v["error"]["message"]
                    .as_str()
                    .unwrap_or("the provider reported an error");
                self.err = Some(privacy::egress::clean(m, 300));
            }
            _ => {}
        }
    }

    fn openai_chunk(&mut self, v: &Value) {
        let c = &v["choices"][0];
        if let Some(t) = c["delta"]["content"].as_str() {
            self.add(t);
        }
        self.tool |= c["delta"]["tool_calls"]
            .as_array()
            .is_some_and(|a| !a.is_empty());
        if let Some(s) = c["finish_reason"].as_str() {
            self.stop = s.into();
        }
        if v["usage"].is_object() {
            self.tokens_in = u(&v["usage"]["prompt_tokens"]);
            self.tokens_out = u(&v["usage"]["completion_tokens"]);
        }
    }

    pub fn finish(self) -> Result<Answer, AiError> {
        if let Some(e) = self.err {
            return Err(bad(e));
        }
        let cut = AiError::CutOff {
            tokens_in: self.tokens_in,
            tokens_out: self.tokens_out,
        };
        if self.stop == "refusal" {
            return Err(AiError::Refused);
        }
        if self.stop == "max_tokens" || self.stop == "length" {
            return Err(cut);
        }
        if !self.done {
            return Err(if self.tokens_out > 0 {
                cut
            } else {
                bad("The answer stream ended early.")
            });
        }
        Ok(Answer {
            json: first_json_object(&self.text),
            tool_called: self.tool,
            tokens_in: self.tokens_in,
            tokens_out: self.tokens_out,
            text: self.text,
        })
    }
}

/// First balanced JSON object in free text (models wrap answers in prose or fences).
pub fn first_json_object(s: &str) -> Option<Value> {
    s.match_indices('{').find_map(|(i, _)| {
        match serde_json::Deserializer::from_str(&s[i..])
            .into_iter::<Value>()
            .next()
        {
            Some(Ok(v)) if v.is_object() => Some(v),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(schema: bool, tool: bool) -> Req {
        Req {
            system: "sys".into(),
            user: "usr".into(),
            schema: schema.then(|| json!({"type":"object"})),
            max_tokens: 99,
            tool_probe: tool,
            stream: false,
        }
    }

    #[test]
    fn anthropic_request_shape() {
        let b = anthropic_body("m", &req(true, true), true);
        assert_eq!(b["output_config"]["format"]["type"], "json_schema");
        assert_eq!(b["output_config"]["effort"], "low");
        assert_eq!(b["fallbacks"], "default");
        assert_eq!(b["tools"][0]["name"], "ping");
        assert_eq!(b["tool_choice"]["type"], "auto");
        assert_eq!(b["tools"][0]["strict"], true);
        assert!(b.get("temperature").is_none() && b.get("thinking").is_none());
        let p = anthropic_body("m", &req(false, false), false);
        assert!(p.get("fallbacks").is_none() && p["output_config"].get("format").is_none());
        assert!(p["output_config"].get("effort").is_none());
    }

    #[test]
    fn official_anthropic_marks_the_system_prompt_cacheable() {
        let b = anthropic_body("m", &req(false, false), true);
        assert_eq!(b["system"][0]["text"], "sys");
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
        assert!(anthropic_body("m", &req(false, false), false)["system"].is_string());
    }

    #[test]
    fn openai_request_shape() {
        let b = openai_body("m", &req(true, true));
        assert!(
            b["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("Reply with only one JSON object")
        );
        assert!(b.get("response_format").is_none());
        assert_eq!(b["tools"][0]["function"]["name"], "ping");
        assert_eq!(b["tools"][0]["function"]["strict"], true);
    }

    #[test]
    fn anthropic_parse() {
        let a = parse_anthropic(r#"{"content":[{"type":"text","text":"{\"ok\":true}"},{"type":"tool_use","name":"ping"}],"usage":{"input_tokens":5,"output_tokens":7}}"#).unwrap();
        assert_eq!(a.json, Some(json!({"ok":true})));
        assert!(a.tool_called);
        assert_eq!((a.tokens_in, a.tokens_out), (5, 7));
        assert!(matches!(
            parse_anthropic(r#"{"stop_reason":"refusal","content":[]}"#),
            Err(AiError::Refused)
        ));
        let cut = r#"{"stop_reason":"max_tokens","content":[{"type":"text","text":"{\"assessments\":["}],"usage":{"input_tokens":9,"output_tokens":16000}}"#;
        assert!(matches!(
            parse_anthropic(cut),
            Err(AiError::CutOff {
                tokens_in: 9,
                tokens_out: 16000
            })
        ));
        for g in ["", "nope", "[]", "{}", "null"] {
            assert!(parse_anthropic(g).is_err(), "{g}");
        }
    }

    #[test]
    fn openai_parse() {
        let a = parse_openai(r#"{"choices":[{"message":{"content":"Sure {\"a\":1}","tool_calls":[{"id":"x"}]}}],"usage":{"prompt_tokens":3,"completion_tokens":4}}"#).unwrap();
        assert_eq!(a.json, Some(json!({"a":1})));
        assert!(a.tool_called);
        assert_eq!((a.tokens_in, a.tokens_out), (3, 4));
        let n = parse_openai(r#"{"choices":[{"message":{"content":"hi"}}]}"#).unwrap();
        assert!(!n.tool_called && n.json.is_none() && n.tokens_in == 0);
        let cut = r#"{"choices":[{"message":{"content":"{\"a\":"},"finish_reason":"length"}],"usage":{"prompt_tokens":2,"completion_tokens":5}}"#;
        match parse_openai(cut) {
            Err(
                e @ AiError::CutOff {
                    tokens_in: 2,
                    tokens_out: 5,
                },
            ) => {
                assert!(e.to_string().contains("cut off"))
            }
            o => panic!("{o:?}"),
        }
        for g in ["", "nope", "{}", r#"{"choices":[]}"#] {
            assert!(parse_openai(g).is_err(), "{g}");
        }
    }

    fn feed(mut s: Sse, lines: &[&str]) -> Result<Answer, AiError> {
        lines.iter().for_each(|l| s.push_line(l));
        s.finish()
    }

    #[test]
    fn stream_flag_in_bodies() {
        let mut r = req(false, false);
        assert!(anthropic_body("m", &r, false).get("stream").is_none());
        assert!(openai_body("m", &r).get("stream").is_none());
        r.stream = true;
        assert_eq!(anthropic_body("m", &r, false)["stream"], true);
        let o = openai_body("m", &r);
        assert_eq!(o["stream"], true);
        assert_eq!(o["stream_options"]["include_usage"], true);
    }

    #[test]
    fn sse_anthropic() {
        let a = feed(
            Sse::anthropic(),
            &[
                "event: message_start",
                r#"data: {"type":"message_start","message":{"usage":{"input_tokens":5}}}"#,
                "garbage",
                "data: {not json",
                ": ping",
                r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"{\"a\""}}"#,
                r#"data: {"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"x"}}"#,
                r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":":1}"}}"#,
                r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}"#,
                r#"data: {"type":"message_stop"}"#,
            ],
        )
        .unwrap();
        assert_eq!(a.text, "{\"a\":1}");
        assert_eq!(
            (a.json, a.tokens_in, a.tokens_out),
            (Some(json!({"a":1})), 5, 7)
        );
        let run = |stop: &str| {
            let start = r#"data: {"type":"message_start","message":{"usage":{"input_tokens":3}}}"#;
            let delta = format!(
                r#"data: {{"type":"message_delta","delta":{{"stop_reason":"{stop}"}},"usage":{{"output_tokens":9}}}}"#
            );
            feed(Sse::anthropic(), &[start, &delta])
        };
        let cut = |r: Result<Answer, AiError>| {
            matches!(
                r,
                Err(AiError::CutOff {
                    tokens_in: 3,
                    tokens_out: 9
                })
            )
        };
        assert!(cut(run("max_tokens")));
        assert!(matches!(run("refusal"), Err(AiError::Refused)));
        // No message_stop: usage seen -> cut off; nothing seen -> early end.
        assert!(cut(run("end_turn")));
        assert!(matches!(feed(Sse::anthropic(), &[]),
            Err(AiError::BadAnswer(m)) if m == "The answer stream ended early."));
        let e = feed(
            Sse::anthropic(),
            &[r#"data: {"type":"error","error":{"message":"over\u001bloaded"}}"#],
        );
        assert!(matches!(e, Err(AiError::BadAnswer(m)) if m.contains("overloaded")));
    }

    #[test]
    fn sse_openai() {
        let a = feed(
            Sse::openai(),
            &[
                r#"data: {"choices":[{"delta":{"role":"assistant"}}]}"#,
                "data: oops",
                r#"data: {"choices":[{"delta":{"content":"Hi {\"a\""}}]}"#,
                r#"data: {"choices":[{"delta":{"content":":2}"},"finish_reason":"stop"}]}"#,
                r#"data: {"choices":[],"usage":{"prompt_tokens":4,"completion_tokens":6}}"#,
                "data: [DONE]",
            ],
        )
        .unwrap();
        assert_eq!(
            (a.json, a.tokens_in, a.tokens_out),
            (Some(json!({"a":2})), 4, 6)
        );
        let cut = feed(
            Sse::openai(),
            &[
                r#"data: {"choices":[{"delta":{"content":"x"},"finish_reason":"length"}]}"#,
                r#"data: {"choices":[],"usage":{"prompt_tokens":2,"completion_tokens":5}}"#,
                "data: [DONE]",
            ],
        );
        assert!(matches!(
            cut,
            Err(AiError::CutOff {
                tokens_in: 2,
                tokens_out: 5
            })
        ));
        let early = feed(
            Sse::openai(),
            &[r#"data: {"choices":[{"delta":{"content":"x"}}]}"#],
        );
        assert!(matches!(early, Err(AiError::BadAnswer(_))));
    }

    #[test]
    fn sse_text_cap() {
        let mut s = Sse::openai();
        let big = format!(
            r#"data: {{"choices":[{{"delta":{{"content":"{}"}}}}]}}"#,
            "x".repeat(MAX_TEXT)
        );
        s.push_line(&big);
        s.push_line(&big);
        s.push_line("data: [DONE]");
        assert!(
            matches!(s.finish(), Err(AiError::BadAnswer(m)) if m == "The reply was too large.")
        );
    }

    #[test]
    fn json_extraction() {
        assert_eq!(
            first_json_object("Sure! {\"a\":{\"b\":1}} done"),
            Some(json!({"a":{"b":1}}))
        );
        assert_eq!(
            first_json_object("{ broken {\"x\":2}"),
            Some(json!({"x":2}))
        );
        assert_eq!(first_json_object("no json"), None);
    }
}
