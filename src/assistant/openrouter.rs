//! OpenRouter chat completions (OpenAI-style), used to reach Claude Sonnet.
//! OPENROUTER_API_KEY switches the assistant on; ASSISTANT_MODEL picks the model
//! (default anthropic/claude-sonnet-5.5); OPENROUTER_BASE_URL is for local tests.

use std::{sync::Arc, time::Duration};

use serde_json::{json, Value};

pub const DEFAULT_MODEL: &str = "anthropic/claude-sonnet-5.5";
const DEFAULT_BASE: &str = "https://openrouter.ai/api/v1";

pub struct OpenRouter {
    http: reqwest::Client,
    key: Arc<str>,
    pub model: String,
    base: String,
}

/// One model turn: text and/or tool calls, with token usage.
#[derive(Debug, Default)]
pub struct Turn {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Arguments as the model wrote them (a JSON string).
    pub arguments: String,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl OpenRouter {
    pub fn from_env() -> Option<Arc<Self>> {
        let key = env("OPENROUTER_API_KEY")?;
        let http = reqwest::Client::builder().timeout(Duration::from_secs(120)).build().ok()?;
        Some(Arc::new(Self {
            http,
            key: key.into(),
            model: env("ASSISTANT_MODEL").unwrap_or_else(|| DEFAULT_MODEL.into()),
            base: env("OPENROUTER_BASE_URL")
                .unwrap_or_else(|| DEFAULT_BASE.into())
                .trim_end_matches('/')
                .into(),
        }))
    }

    /// `tools_on = false` makes the model answer without calling more tools.
    pub async fn chat(
        &self,
        messages: &[Value],
        tools: &Value,
        tools_on: bool,
    ) -> Result<Turn, String> {
        let body = json!({
            "model": self.model,
            "messages": messages,
            "tools": tools,
            "tool_choice": if tools_on { "auto" } else { "none" },
            "max_tokens": 4096,
            "reasoning": { "effort": "medium" },
            "usage": { "include": true }
        });
        let res = self
            .http
            .post(format!("{}/chat/completions", self.base))
            .bearer_auth(&*self.key)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("model request failed: {e}"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|e| format!("model reply unreadable: {e}"))?;
        if !status.is_success() || v.get("error").is_some() {
            let msg =
                v.pointer("/error/message").and_then(Value::as_str).unwrap_or("unknown error");
            return Err(format!(
                "model error {}: {}",
                status.as_u16(),
                msg.chars().take(300).collect::<String>()
            ));
        }
        parse_turn(&v).ok_or_else(|| "model reply had no choices".into())
    }
}

pub fn parse_turn(v: &Value) -> Option<Turn> {
    let choice = v.pointer("/choices/0")?;
    let msg = choice.get("message")?;
    let tool_calls = msg
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .filter_map(|c| {
                    Some(ToolCall {
                        id: c.get("id")?.as_str()?.to_string(),
                        name: c.pointer("/function/name")?.as_str()?.to_string(),
                        arguments: c
                            .pointer("/function/arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("{}")
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let tokens = |k: &str| v.pointer(&format!("/usage/{k}")).and_then(Value::as_i64).unwrap_or(0);
    Some(Turn {
        text: msg.get("content").and_then(Value::as_str).unwrap_or("").trim().to_string(),
        tool_calls,
        finish: choice.get("finish_reason").and_then(Value::as_str).unwrap_or("").to_string(),
        input_tokens: tokens("prompt_tokens"),
        output_tokens: tokens("completion_tokens"),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_tool_calls_and_usage() {
        let t = parse_turn(&json!({"choices": [{"finish_reason": "tool_calls", "message": {"content": null,
            "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "list_campaigns", "arguments": "{\"limit\":5}"}},
                           {"id": "c2", "function": {"name": "list_ad_accounts"}}]}}],
            "usage": {"prompt_tokens": 1200, "completion_tokens": 80}})).unwrap();
        assert_eq!(t.text, "");
        assert_eq!(t.tool_calls.len(), 2);
        assert_eq!(t.tool_calls[1].arguments, "{}");
        assert_eq!((t.input_tokens, t.output_tokens, t.finish.as_str()), (1200, 80, "tool_calls"));
        let done = parse_turn(&json!({"choices": [{"finish_reason": "stop", "message": {"content": " Spend is up 12%. "}}]})).unwrap();
        assert_eq!(done.text, "Spend is up 12%.");
        assert!(parse_turn(&json!({"choices": []})).is_none());
    }
}
