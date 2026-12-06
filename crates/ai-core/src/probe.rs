//! No-data capability probe: tools + JSON decide the tier (spec §2).
use crate::AiError;
use crate::conn::{Connection, Tier};
use crate::http::send_with;
use crate::wire::Req;
use serde_json::json;
use std::time::Duration;

/// Map a probe failure to the exact fix the user should try.
pub fn fix(e: &AiError) -> String {
    match e {
        AiError::Http {
            status: 401 | 403, ..
        } => "The key was refused. Check it and save again.".into(),
        AiError::Network(_) => format!("{e} Is the local server running?"),
        other => other.to_string(),
    }
}

/// The probe's JSON answer shape.
pub(crate) fn schema() -> serde_json::Value {
    json!({"type":"object","properties":{"ok":{"type":"boolean"}},"required":["ok"],"additionalProperties":false})
}

/// `None` tier: the check could not run (offline, unreachable, refused key, HTTP error), so nothing is known.
pub fn probe_api(conn: &Connection, key: Option<&str>) -> (Option<Tier>, String) {
    let t = Duration::from_secs(15); // two requests stay within the 30 s budget
    let model = &conn.models.summary;
    let no = std::sync::atomic::AtomicBool::new(false);
    let ask = |tool: bool| {
        send_with(
            conn,
            key,
            model,
            &Req {
                system: "This is a capability check. Follow the instruction exactly.".into(),
                user: if tool {
                    "Call the ping tool with ok=true.".into()
                } else {
                    r#"Reply with {"ok": true}"#.into()
                },
                schema: (!tool).then(schema),
                max_tokens: 64,
                tool_probe: tool,
                stream: false,
            },
            t,
            &no,
            &|_| {},
        )
    };
    // Unusable connection (offline, bad key, unreachable): no point asking again, and no tier is known.
    // Other HTTP errors on the tool request may just mean "no tools", so only the JSON request treats them as fatal.
    let fatal = |e: &AiError, any_http: bool| match e {
        AiError::Offline(_) | AiError::Network(_) => true,
        AiError::Http { status, .. } => any_http || matches!(status, 401 | 403),
        _ => false,
    };
    let tools = match ask(true) {
        Ok(a) => a.tool_called,
        Err(e) if fatal(&e, false) => return (None, fix(&e)),
        Err(_) => false,
    };
    let json_ok = match ask(false) {
        Ok(a) => a.json.is_some_and(|j| j["ok"] == true),
        Err(e) if fatal(&e, true) => return (None, fix(&e)),
        Err(_) => false,
    };
    let (tier, note) = match (tools, json_ok) {
        (true, true) => (Tier::Full, "Tools and JSON answers work."),
        (false, true) => (Tier::SingleShot, "JSON answers work; tool calls do not."),
        _ => (
            Tier::ChatOnly,
            "This model cannot return structured answers, so assessments are off.",
        ),
    };
    (Some(tier), note.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixes() {
        let h = AiError::Http {
            status: 401,
            message: "x".into(),
        };
        assert!(fix(&h).contains("key was refused"));
        assert!(fix(&AiError::Network("refused".into())).contains("local server"));
    }
}
