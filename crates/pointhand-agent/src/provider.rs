// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Step providers: one model call returns one step (a tool call or text).
//!
//! [`HttpStepProvider`] speaks the Anthropic Messages, OpenAI-compatible Chat
//! Completions and Ollama chat formats over a [`Transport`] the app supplies
//! (its existing HTTP client). Every call is cancellable. Ollama models that
//! answer with text instead of a tool call are parsed by [`parse_text_step`].
//! API keys are passed per call from the secret store and never logged.

use std::future::Future;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::tools::ToolSpec;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Tool {
        id: String,
        name: String,
        args: Value,
    },
    Text(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    /// Base64 JPEG.
    Jpeg(String),
    ToolCall {
        id: String,
        name: String,
        args: Value,
    },
    ToolResult {
        id: String,
        name: String,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub role: Role,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepRequest {
    pub system: String,
    pub tools: Vec<ToolSpec>,
    pub turns: Vec<Turn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderError {
    Cancelled,
    Http(String),
    BadResponse(String),
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::Cancelled => write!(f, "cancelled"),
            ProviderError::Http(e) => write!(f, "request failed: {e}"),
            ProviderError::BadResponse(e) => write!(f, "unexpected model response: {e}"),
        }
    }
}

pub trait StepProvider: Send + Sync {
    fn next_step(
        &self,
        req: &StepRequest,
        cancel: &CancellationToken,
    ) -> impl Future<Output = Result<Step, ProviderError>> + Send;
}

/// POSTs JSON and returns the JSON response. Implemented by the app.
pub trait Transport: Send + Sync {
    fn post_json(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
    ) -> impl Future<Output = Result<Value, String>> + Send;

    /// POSTs JSON and calls `on_line` for every line of a streamed reply.
    /// Transports without streaming return an error, and the provider falls
    /// back to `post_json`.
    fn post_lines(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &Value,
        _on_line: &mut (dyn FnMut(&str) -> bool + Send),
    ) -> impl Future<Output = Result<(), String>> + Send {
        async { Err(NO_STREAMING.to_string()) }
    }
}

/// Receives streamed text.
pub type TextSink = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

/// Error a transport returns when it cannot stream.
pub const NO_STREAMING: &str = "streaming not supported";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    Anthropic,
    OpenAi,
    Ollama,
}

pub struct HttpStepProvider<T: Transport> {
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    /// Read from the secret store when the provider is built; empty for Ollama.
    pub api_key: String,
    pub transport: T,
    /// Stream the reply (falls back to one request when the transport can't).
    pub stream: bool,
    /// Called with text as it streams in. Never typed text from the user.
    pub on_text: Option<TextSink>,
    /// OpenAI reasoning models only (see speed::takes_reasoning_effort).
    pub reasoning_effort: Option<String>,
}

impl<T: Transport> HttpStepProvider<T> {
    pub fn endpoint(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        match self.kind {
            ProviderKind::Anthropic => format!("{base}/v1/messages"),
            ProviderKind::OpenAi if base.ends_with("/v1") => format!("{base}/chat/completions"),
            ProviderKind::OpenAi => format!("{base}/v1/chat/completions"),
            ProviderKind::Ollama => format!("{base}/api/chat"),
        }
    }

    pub fn headers(&self) -> Vec<(String, String)> {
        match self.kind {
            ProviderKind::Anthropic => vec![
                ("x-api-key".into(), self.api_key.clone()),
                ("anthropic-version".into(), "2023-06-01".into()),
            ],
            ProviderKind::OpenAi => {
                vec![("Authorization".into(), format!("Bearer {}", self.api_key))]
            }
            ProviderKind::Ollama => vec![],
        }
    }

    pub fn body(&self, req: &StepRequest) -> Value {
        match self.kind {
            ProviderKind::Anthropic => anthropic_body(&self.model, req),
            ProviderKind::OpenAi => {
                let mut body = openai_body(&self.model, req);
                if let Some(effort) = &self.reasoning_effort {
                    if crate::speed::takes_reasoning_effort(self.kind, &self.model) {
                        body["reasoning_effort"] = Value::String(effort.clone());
                    }
                }
                body
            }
            ProviderKind::Ollama => ollama_body(&self.model, req),
        }
    }

    async fn stream_once(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &Value,
    ) -> Result<Value, String> {
        let mut body = body.clone();
        body["stream"] = Value::Bool(true);
        let mut asm = crate::stream::Assembler::new(self.kind);
        let mut failure: Option<String> = None;
        let on_text = self.on_text.clone();
        let mut on_line = |line: &str| -> bool {
            match asm.push_line(line) {
                Ok(Some(t)) => {
                    if let Some(f) = &on_text {
                        f(&t);
                    }
                    true
                }
                Ok(None) => !asm.is_done(),
                Err(e) => {
                    failure = Some(e);
                    false
                }
            }
        };
        self.transport
            .post_lines(url, headers, &body, &mut on_line)
            .await?;
        if let Some(e) = failure {
            return Err(e);
        }
        asm.finish()
    }

    pub fn parse(&self, v: &Value) -> Result<Step, ProviderError> {
        match self.kind {
            ProviderKind::Anthropic => parse_anthropic(v),
            ProviderKind::OpenAi => parse_openai(v),
            ProviderKind::Ollama => parse_ollama(v),
        }
    }
}

impl<T: Transport> StepProvider for HttpStepProvider<T> {
    async fn next_step(
        &self,
        req: &StepRequest,
        cancel: &CancellationToken,
    ) -> Result<Step, ProviderError> {
        let url = self.endpoint();
        let headers = self.headers();
        let body = self.body(req);
        if self.stream {
            match tokio::select! {
                _ = cancel.cancelled() => return Err(ProviderError::Cancelled),
                r = self.stream_once(&url, &headers, &body) => r,
            } {
                Err(e) if e == NO_STREAMING => {}
                Err(e) => return Err(ProviderError::Http(e)),
                Ok(v) => return self.parse(&v),
            }
        }
        tokio::select! {
            _ = cancel.cancelled() => Err(ProviderError::Cancelled),
            r = self.transport.post_json(&url, &headers, &body) => {
                let v = r.map_err(ProviderError::Http)?;
                self.parse(&v)
            }
        }
    }
}

pub fn anthropic_body(model: &str, req: &StepRequest) -> Value {
    let messages: Vec<Value> = req
        .turns
        .iter()
        .map(|t| {
            let content: Vec<Value> = t
                .parts
                .iter()
                .map(|p| match p {
                    Part::Text(s) => json!({ "type": "text", "text": s }),
                    Part::Jpeg(b) => json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": b } }),
                    Part::ToolCall { id, name, args } => json!({ "type": "tool_use", "id": id, "name": name, "input": args }),
                    Part::ToolResult { id, text, .. } => json!({ "type": "tool_result", "tool_use_id": id, "content": text }),
                })
                .collect();
            json!({ "role": role(t.role), "content": content })
        })
        .collect();
    let tools: Vec<Value> = req
        .tools
        .iter()
        .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": clean_schema(&t.input_schema) }))
        .collect();
    json!({ "model": model, "max_tokens": 1024, "system": req.system, "tools": tools, "tool_choice": { "type": "any" }, "messages": messages })
}

pub fn openai_body(model: &str, req: &StepRequest) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": req.system })];
    for t in &req.turns {
        let mut content = Vec::new();
        let mut calls = Vec::new();
        for p in &t.parts {
            match p {
                Part::Text(s) => content.push(json!({ "type": "text", "text": s })),
                Part::Jpeg(b) => content.push(json!({ "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{b}") } })),
                Part::ToolCall { id, name, args } => calls.push(json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args.to_string() } })),
                Part::ToolResult { id, text, .. } => messages.push(json!({ "role": "tool", "tool_call_id": id, "content": text })),
            }
        }
        if !calls.is_empty() {
            messages
                .push(json!({ "role": "assistant", "content": Value::Null, "tool_calls": calls }));
        } else if !content.is_empty() {
            messages.push(json!({ "role": role(t.role), "content": content }));
        }
    }
    json!({ "model": model, "messages": messages, "tools": function_tools(req), "tool_choice": "required" })
}

pub fn ollama_body(model: &str, req: &StepRequest) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": req.system })];
    for t in &req.turns {
        let mut text = Vec::new();
        let mut images = Vec::new();
        for p in &t.parts {
            match p {
                Part::Text(s) => text.push(s.clone()),
                Part::Jpeg(b) => images.push(b.clone()),
                Part::ToolCall { name, args, .. } => messages.push(json!({ "role": "assistant", "content": "", "tool_calls": [{ "function": { "name": name, "arguments": args } }] })),
                Part::ToolResult { name, text: r, .. } => messages.push(json!({ "role": "tool", "content": format!("{name}: {r}") })),
            }
        }
        if !text.is_empty() || !images.is_empty() {
            let mut m = json!({ "role": role(t.role), "content": text.join("\n") });
            if !images.is_empty() {
                m["images"] = json!(images);
            }
            messages.push(m);
        }
    }
    json!({ "model": model, "messages": messages, "tools": function_tools(req), "stream": false })
}

fn role(r: Role) -> &'static str {
    match r {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

fn function_tools(req: &StepRequest) -> Vec<Value> {
    req.tools
        .iter()
        .map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": clean_schema(&t.input_schema) } }))
        .collect()
}

/// Drops the draft-07 "$schema" marker some providers reject.
fn clean_schema(s: &Value) -> Value {
    let mut s = s.clone();
    if let Some(o) = s.as_object_mut() {
        o.remove("$schema");
    }
    s
}

pub fn parse_anthropic(v: &Value) -> Result<Step, ProviderError> {
    let content = v["content"]
        .as_array()
        .ok_or_else(|| ProviderError::BadResponse("no content".into()))?;
    if let Some(c) = content.iter().find(|c| c["type"] == "tool_use") {
        return Ok(Step::Tool {
            id: c["id"].as_str().unwrap_or_default().to_string(),
            name: c["name"].as_str().unwrap_or_default().to_string(),
            args: c["input"].clone(),
        });
    }
    let text: Vec<&str> = content.iter().filter_map(|c| c["text"].as_str()).collect();
    Ok(Step::Text(text.join("\n")))
}

pub fn parse_openai(v: &Value) -> Result<Step, ProviderError> {
    let msg = &v["choices"][0]["message"];
    if msg.is_null() {
        return Err(ProviderError::BadResponse("no choices".into()));
    }
    if let Some(call) = msg["tool_calls"].as_array().and_then(|a| a.first()) {
        let raw = call["function"]["arguments"].as_str().unwrap_or("{}");
        let args = serde_json::from_str(raw)
            .map_err(|e| ProviderError::BadResponse(format!("arguments: {e}")))?;
        return Ok(Step::Tool {
            id: call["id"].as_str().unwrap_or_default().to_string(),
            name: call["function"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            args,
        });
    }
    Ok(Step::Text(
        msg["content"].as_str().unwrap_or_default().to_string(),
    ))
}

pub fn parse_ollama(v: &Value) -> Result<Step, ProviderError> {
    let msg = &v["message"];
    if msg.is_null() {
        return Err(ProviderError::BadResponse("no message".into()));
    }
    if let Some(call) = msg["tool_calls"].as_array().and_then(|a| a.first()) {
        let args = match &call["function"]["arguments"] {
            Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
            other => other.clone(),
        };
        return Ok(Step::Tool {
            id: "ollama-0".into(),
            name: call["function"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            args,
        });
    }
    let text = msg["content"].as_str().unwrap_or_default();
    Ok(parse_text_step(text).unwrap_or_else(|| Step::Text(text.to_string())))
}

/// Text fallback for models without tool calling: the first JSON object in
/// the text with a tool name ("tool", "name" or "action") and its arguments
/// ("args", "arguments", "input" or "parameters").
pub fn parse_text_step(text: &str) -> Option<Step> {
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(off) = text[start..].find('{') {
        let open = start + off;
        let mut depth = 0i32;
        let mut in_str = false;
        let mut esc = false;
        for (i, &b) in bytes.iter().enumerate().skip(open) {
            if in_str {
                match (esc, b) {
                    (true, _) => esc = false,
                    (false, b'\\') => esc = true,
                    (false, b'"') => in_str = false,
                    _ => {}
                }
                continue;
            }
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        if let Ok(v) = serde_json::from_str::<Value>(&text[open..=i]) {
                            let name = ["tool", "name", "action"]
                                .iter()
                                .find_map(|k| v[*k].as_str());
                            if let Some(name) = name {
                                let args = ["args", "arguments", "input", "parameters"]
                                    .iter()
                                    .map(|k| v[*k].clone())
                                    .find(|a| a.is_object())
                                    .unwrap_or_else(|| json!({}));
                                return Some(Step::Tool {
                                    id: "text-0".into(),
                                    name: name.to_string(),
                                    args,
                                });
                            }
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
        start = open + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn req() -> StepRequest {
        StepRequest {
            system: "sys".into(),
            tools: crate::tools::table(),
            turns: vec![
                Turn {
                    role: Role::User,
                    parts: vec![Part::Text("goal".into()), Part::Jpeg("AAAA".into())],
                },
                Turn {
                    role: Role::Assistant,
                    parts: vec![Part::ToolCall {
                        id: "c1".into(),
                        name: "click".into(),
                        args: json!({ "element_index": 2 }),
                    }],
                },
                Turn {
                    role: Role::User,
                    parts: vec![Part::ToolResult {
                        id: "c1".into(),
                        name: "click".into(),
                        text: "ok".into(),
                    }],
                },
            ],
        }
    }

    type Seen = (String, Vec<(String, String)>);

    struct Fake {
        reply: Value,
        seen: Mutex<Vec<Seen>>,
    }
    impl Transport for Fake {
        async fn post_json(
            &self,
            url: &str,
            headers: &[(String, String)],
            _body: &Value,
        ) -> Result<Value, String> {
            self.seen
                .lock()
                .unwrap()
                .push((url.to_string(), headers.to_vec()));
            Ok(self.reply.clone())
        }
    }
    struct Never;
    impl Transport for Never {
        async fn post_json(
            &self,
            _: &str,
            _: &[(String, String)],
            _: &Value,
        ) -> Result<Value, String> {
            std::future::pending().await
        }
    }

    fn provider<T: Transport>(kind: ProviderKind, base: &str, t: T) -> HttpStepProvider<T> {
        HttpStepProvider {
            kind,
            base_url: base.into(),
            model: "m".into(),
            api_key: "k".into(),
            transport: t,
            stream: false,
            on_text: None,
            reasoning_effort: None,
        }
    }

    struct Lines(Vec<&'static str>, Mutex<Option<Value>>);
    impl Transport for Lines {
        async fn post_json(
            &self,
            _: &str,
            _: &[(String, String)],
            _: &Value,
        ) -> Result<Value, String> {
            Err("should stream".into())
        }
        async fn post_lines(
            &self,
            _: &str,
            _: &[(String, String)],
            body: &Value,
            on_line: &mut (dyn FnMut(&str) -> bool + Send),
        ) -> Result<(), String> {
            *self.1.lock().unwrap() = Some(body.clone());
            for l in &self.0 {
                if !on_line(l) {
                    break;
                }
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn streams_and_reports_text() {
        let t = Lines(
            vec![
                r#"data: {"choices":[{"delta":{"content":"Looking"}}]}"#,
                r#"data: {"choices":[{"delta":{"content":" now"}}]}"#,
                r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
                "data: [DONE]",
            ],
            Mutex::new(None),
        );
        let mut p = provider(ProviderKind::OpenAi, "https://example.invalid/v1", t);
        p.stream = true;
        let seen = std::sync::Arc::new(Mutex::new(String::new()));
        let s2 = seen.clone();
        p.on_text = Some(std::sync::Arc::new(move |t: &str| {
            s2.lock().unwrap().push_str(t)
        }));
        let step = p
            .next_step(&req(), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(step, Step::Text("Looking now".into()));
        assert_eq!(*seen.lock().unwrap(), "Looking now");
        assert_eq!(
            p.transport.1.lock().unwrap().as_ref().unwrap()["stream"],
            true
        );
        // A bad line stops the stream with an error.
        let t = Lines(vec!["data: {oops"], Mutex::new(None));
        let mut p = provider(ProviderKind::OpenAi, "https://example.invalid/v1", t);
        p.stream = true;
        assert!(matches!(
            p.next_step(&req(), &CancellationToken::new()).await,
            Err(ProviderError::Http(_))
        ));
    }

    #[tokio::test]
    async fn falls_back_when_transport_cannot_stream() {
        let fake = Fake {
            reply: json!({ "message": { "content": "ok" } }),
            seen: Mutex::new(Vec::new()),
        };
        let mut p = provider(ProviderKind::Ollama, "http://127.0.0.1:11434", fake);
        p.stream = true;
        let step = p
            .next_step(&req(), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(step, Step::Text("ok".into()));
        assert_eq!(p.transport.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn reasoning_effort_only_for_models_that_take_it() {
        let mut p = provider(ProviderKind::OpenAi, "https://x", Never);
        p.reasoning_effort = Some("low".into());
        assert!(p.body(&req()).get("reasoning_effort").is_none(), "model m");
        p.model = "gpt-5-mini".into();
        assert_eq!(p.body(&req())["reasoning_effort"], "low");
        p.kind = ProviderKind::Anthropic;
        assert!(p.body(&req()).get("reasoning_effort").is_none());
    }

    #[test]
    fn anthropic_round_trip() {
        let b = anthropic_body("m", &req());
        assert_eq!(
            b["messages"][0]["content"][1]["source"]["media_type"],
            "image/jpeg"
        );
        assert_eq!(b["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(b["messages"][2]["content"][0]["tool_use_id"], "c1");
        assert!(b["tools"][0]["input_schema"].get("$schema").is_none());
        let s = parse_anthropic(&json!({ "content": [{ "type": "text", "text": "ok" }, { "type": "tool_use", "id": "t", "name": "done", "input": { "summary": "x" } }] })).unwrap();
        assert_eq!(
            s,
            Step::Tool {
                id: "t".into(),
                name: "done".into(),
                args: json!({ "summary": "x" })
            }
        );
        assert_eq!(
            parse_anthropic(&json!({ "content": [{ "type": "text", "text": "hi" }] })).unwrap(),
            Step::Text("hi".into())
        );
        assert!(parse_anthropic(&json!({})).is_err());
    }

    #[test]
    fn openai_round_trip() {
        let b = openai_body("m", &req());
        assert_eq!(b["messages"][0]["role"], "system");
        assert!(b["messages"][1]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/jpeg;base64,"));
        assert_eq!(
            b["messages"][2]["tool_calls"][0]["function"]["arguments"],
            "{\"element_index\":2}"
        );
        assert_eq!(b["messages"][3]["role"], "tool");
        let s = parse_openai(&json!({ "choices": [{ "message": { "tool_calls": [{ "id": "a", "function": { "name": "click", "arguments": "{\"element_index\":3}" } }] } }] })).unwrap();
        assert_eq!(
            s,
            Step::Tool {
                id: "a".into(),
                name: "click".into(),
                args: json!({ "element_index": 3 })
            }
        );
        assert_eq!(
            parse_openai(&json!({ "choices": [{ "message": { "content": "hm" } }] })).unwrap(),
            Step::Text("hm".into())
        );
        assert!(parse_openai(&json!({ "choices": [{ "message": { "tool_calls": [{ "function": { "name": "x", "arguments": "{bad" } }] } }] })).is_err());
        assert!(parse_openai(&json!({})).is_err());
    }

    #[test]
    fn ollama_round_trip_and_text_fallback() {
        let b = ollama_body("m", &req());
        assert_eq!(b["messages"][1]["images"][0], "AAAA");
        assert_eq!(b["stream"], false);
        let s = parse_ollama(&json!({ "message": { "tool_calls": [{ "function": { "name": "click", "arguments": { "element_index": 1 } } }] } })).unwrap();
        assert!(matches!(s, Step::Tool { ref name, .. } if name == "click"));
        let s = parse_ollama(&json!({ "message": { "content": "I will click. {\"tool\": \"click\", \"args\": {\"element_index\": 4}}" } })).unwrap();
        assert_eq!(
            s,
            Step::Tool {
                id: "text-0".into(),
                name: "click".into(),
                args: json!({ "element_index": 4 })
            }
        );
        assert_eq!(
            parse_ollama(&json!({ "message": { "content": "no idea" } })).unwrap(),
            Step::Text("no idea".into())
        );
        assert!(parse_ollama(&json!({})).is_err());
    }

    #[test]
    fn text_fallback_skips_braces_in_strings_and_objects_without_a_tool() {
        assert_eq!(
            parse_text_step(
                "{\"note\": 1} then {\"action\": \"done\", \"input\": {\"summary\": \"a } b\"}}"
            ),
            Some(Step::Tool {
                id: "text-0".into(),
                name: "done".into(),
                args: json!({ "summary": "a } b" })
            })
        );
        assert_eq!(
            parse_text_step("{\"name\": \"report\"}"),
            Some(Step::Tool {
                id: "text-0".into(),
                name: "report".into(),
                args: json!({})
            })
        );
        assert_eq!(parse_text_step("{broken"), None);
        assert_eq!(parse_text_step("plain"), None);
    }

    #[tokio::test]
    async fn endpoints_headers_and_cancel() {
        let f = Fake {
            reply: json!({ "content": [{ "type": "text", "text": "x" }] }),
            seen: Mutex::new(vec![]),
        };
        let p = provider(ProviderKind::Anthropic, "https://api.anthropic.com/", f);
        assert_eq!(
            p.next_step(&req(), &CancellationToken::new())
                .await
                .unwrap(),
            Step::Text("x".into())
        );
        let seen = p.transport.seen.lock().unwrap().clone();
        assert_eq!(seen[0].0, "https://api.anthropic.com/v1/messages");
        assert!(seen[0].1.iter().any(|(k, v)| k == "x-api-key" && v == "k"));

        assert_eq!(
            provider(ProviderKind::OpenAi, "https://x/v1", Never).endpoint(),
            "https://x/v1/chat/completions"
        );
        assert_eq!(
            provider(ProviderKind::OpenAi, "https://x", Never).endpoint(),
            "https://x/v1/chat/completions"
        );
        assert_eq!(
            provider(ProviderKind::OpenAi, "https://x", Never).headers()[0].1,
            "Bearer k"
        );
        let o = provider(ProviderKind::Ollama, "http://127.0.0.1:11434", Never);
        assert_eq!(o.endpoint(), "http://127.0.0.1:11434/api/chat");
        assert!(o.headers().is_empty());
        let c = CancellationToken::new();
        c.cancel();
        assert_eq!(o.next_step(&req(), &c).await, Err(ProviderError::Cancelled));
        assert_eq!(ProviderError::Cancelled.to_string(), "cancelled");
        assert!(ProviderError::Http("x".into()).to_string().contains("x"));
        assert!(ProviderError::BadResponse("y".into())
            .to_string()
            .contains("y"));
    }
}
