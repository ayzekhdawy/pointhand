// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy.
//! Streaming model replies. Each provider streams a different line format;
//! `Assembler` turns the lines back into the provider's normal (non-streaming)
//! JSON, so the same parsers handle both. Text deltas are passed on as they
//! arrive, so the UI can show progress and Stop can drop the connection at
//! any point.

use serde_json::{json, Map, Value};

use crate::provider::ProviderKind;

/// Collects one streamed reply.
#[derive(Debug)]
pub struct Assembler {
    kind: ProviderKind,
    text: String,
    /// OpenAI tool calls by index: (id, name, arguments so far).
    calls: Vec<(String, String, String)>,
    /// Anthropic content blocks by index.
    blocks: Vec<Value>,
    /// Anthropic tool input JSON so far, per block.
    partial: Vec<String>,
    /// Ollama tool calls (sent whole).
    ollama_calls: Option<Value>,
    done: bool,
}

impl Assembler {
    pub fn new(kind: ProviderKind) -> Self {
        Self {
            kind,
            text: String::new(),
            calls: Vec::new(),
            blocks: Vec::new(),
            partial: Vec::new(),
            ollama_calls: None,
            done: false,
        }
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Feeds one line. Returns the text delta it carried, if any.
    pub fn push_line(&mut self, line: &str) -> Result<Option<String>, String> {
        let line = line.trim();
        if line.is_empty() || line.starts_with(':') || line.starts_with("event:") {
            return Ok(None);
        }
        let data = match self.kind {
            ProviderKind::Ollama => line,
            _ => match line.strip_prefix("data:") {
                Some(d) => d.trim(),
                None => return Ok(None),
            },
        };
        if data == "[DONE]" {
            self.done = true;
            return Ok(None);
        }
        let v: Value = serde_json::from_str(data).map_err(|e| format!("stream: {e}"))?;
        if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string);
            return Err(msg.unwrap_or_else(|| err.to_string()));
        }
        let delta = match self.kind {
            ProviderKind::OpenAi => self.openai(&v),
            ProviderKind::Anthropic => self.anthropic(&v),
            ProviderKind::Ollama => self.ollama(&v),
        };
        if let Some(d) = &delta {
            self.text.push_str(d);
        }
        Ok(delta)
    }

    fn openai(&mut self, v: &Value) -> Option<String> {
        let choice = &v["choices"][0];
        if choice["finish_reason"].is_string() {
            self.done = true;
        }
        let delta = &choice["delta"];
        if let Some(calls) = delta["tool_calls"].as_array() {
            for c in calls {
                let i = c["index"].as_u64().unwrap_or(0) as usize;
                while self.calls.len() <= i {
                    self.calls.push(Default::default());
                }
                let slot = &mut self.calls[i];
                if let Some(id) = c["id"].as_str() {
                    slot.0 = id.to_string();
                }
                if let Some(n) = c["function"]["name"].as_str() {
                    slot.1.push_str(n);
                }
                if let Some(a) = c["function"]["arguments"].as_str() {
                    slot.2.push_str(a);
                }
            }
        }
        delta["content"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    fn anthropic(&mut self, v: &Value) -> Option<String> {
        let i = v["index"].as_u64().unwrap_or(0) as usize;
        match v["type"].as_str().unwrap_or("") {
            "content_block_start" => {
                while self.blocks.len() <= i {
                    self.blocks.push(Value::Null);
                    self.partial.push(String::new());
                }
                self.blocks[i] = v["content_block"].clone();
                None
            }
            "content_block_delta" => {
                let d = &v["delta"];
                match d["type"].as_str().unwrap_or("") {
                    "text_delta" => {
                        let t = d["text"].as_str().unwrap_or("").to_string();
                        if let Some(Value::Object(b)) = self.blocks.get_mut(i) {
                            let old = b
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            b.insert("text".into(), Value::String(old + &t));
                        }
                        Some(t).filter(|s| !s.is_empty())
                    }
                    "input_json_delta" => {
                        if let Some(p) = self.partial.get_mut(i) {
                            p.push_str(d["partial_json"].as_str().unwrap_or(""));
                        }
                        None
                    }
                    _ => None,
                }
            }
            "message_stop" => {
                self.done = true;
                None
            }
            _ => None,
        }
    }

    fn ollama(&mut self, v: &Value) -> Option<String> {
        if v["done"].as_bool() == Some(true) {
            self.done = true;
        }
        let msg = &v["message"];
        if msg["tool_calls"].is_array() {
            self.ollama_calls = Some(msg["tool_calls"].clone());
        }
        msg["content"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    /// The reply in the provider's non-streaming shape.
    pub fn finish(self) -> Result<Value, String> {
        Ok(match self.kind {
            ProviderKind::OpenAi => {
                let calls: Vec<Value> = self
                    .calls
                    .into_iter()
                    .filter(|c| !c.1.is_empty())
                    .map(|(id, name, args)| {
                        let args = if args.trim().is_empty() { "{}".to_string() } else { args };
                        json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args } })
                    })
                    .collect();
                let mut msg = Map::new();
                msg.insert("content".into(), Value::String(self.text));
                if !calls.is_empty() {
                    msg.insert("tool_calls".into(), Value::Array(calls));
                }
                json!({ "choices": [{ "message": Value::Object(msg) }] })
            }
            ProviderKind::Anthropic => {
                let mut content = Vec::new();
                for (mut b, p) in self.blocks.into_iter().zip(self.partial) {
                    if b["type"] == "tool_use" {
                        let input = if p.trim().is_empty() {
                            b.get("input").cloned().unwrap_or(json!({}))
                        } else {
                            serde_json::from_str(&p).map_err(|e| format!("tool input: {e}"))?
                        };
                        b["input"] = input;
                    }
                    if !b.is_null() {
                        content.push(b);
                    }
                }
                json!({ "content": content })
            }
            ProviderKind::Ollama => {
                let mut msg = Map::new();
                msg.insert("content".into(), Value::String(self.text));
                if let Some(c) = self.ollama_calls {
                    msg.insert("tool_calls".into(), c);
                }
                json!({ "message": Value::Object(msg) })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{parse_anthropic, parse_ollama, parse_openai, Step};

    fn feed(kind: ProviderKind, lines: &[&str]) -> (Value, String) {
        let mut a = Assembler::new(kind);
        let mut deltas = String::new();
        for l in lines {
            if let Some(d) = a.push_line(l).unwrap() {
                deltas.push_str(&d);
            }
        }
        assert!(a.is_done());
        (a.finish().unwrap(), deltas)
    }

    #[test]
    fn openai_tool_call_from_deltas() {
        let (v, deltas) = feed(
            ProviderKind::OpenAi,
            &[
                ": keep-alive",
                r#"data: {"choices":[{"delta":{"content":"Clicking "}}]}"#,
                r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"click","arguments":"{\"element_"}}]}}]}"#,
                r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"index\":4}"}}]}}]}"#,
                r#"data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
                "data: [DONE]",
            ],
        );
        assert_eq!(deltas, "Clicking ");
        match parse_openai(&v).unwrap() {
            Step::Tool { id, name, args } => {
                assert_eq!((id.as_str(), name.as_str()), ("c1", "click"));
                assert_eq!(args["element_index"], 4);
            }
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn anthropic_tool_use_from_events() {
        let (v, deltas) = feed(
            ProviderKind::Anthropic,
            &[
                "event: message_start",
                r#"data: {"type":"message_start","message":{}}"#,
                r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
                r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Opening Mail"}}"#,
                r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"type_text","input":{}}}"#,
                r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"text\":"}}"#,
                r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"hi\"}"}}"#,
                r#"data: {"type":"message_stop"}"#,
            ],
        );
        assert_eq!(deltas, "Opening Mail");
        match parse_anthropic(&v).unwrap() {
            Step::Tool { name, args, .. } => {
                assert_eq!(name, "type_text");
                assert_eq!(args["text"], "hi");
            }
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn ollama_ndjson_text_and_tools() {
        let (v, deltas) = feed(
            ProviderKind::Ollama,
            &[
                r#"{"message":{"content":"Do"},"done":false}"#,
                r#"{"message":{"content":"ne."},"done":false}"#,
                r#"{"message":{"content":""},"done":true}"#,
            ],
        );
        assert_eq!(deltas, "Done.");
        assert_eq!(parse_ollama(&v).unwrap(), Step::Text("Done.".into()));
        let (v, _) = feed(
            ProviderKind::Ollama,
            &[
                r#"{"message":{"content":"","tool_calls":[{"function":{"name":"click","arguments":{"element_index":2}}}]},"done":true}"#,
            ],
        );
        assert!(matches!(parse_ollama(&v).unwrap(), Step::Tool { .. }));
    }

    #[test]
    fn stream_errors_surface() {
        let mut a = Assembler::new(ProviderKind::Anthropic);
        let e = a
            .push_line(r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#)
            .unwrap_err();
        assert_eq!(e, "Overloaded");
        let mut a = Assembler::new(ProviderKind::OpenAi);
        assert!(a.push_line("data: {oops").is_err());
        assert_eq!(a.push_line("no prefix").unwrap(), None);
        let mut a = Assembler::new(ProviderKind::Anthropic);
        a.push_line(r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"n","input":{}}}"#).unwrap();
        a.push_line(r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{bad"}}"#).unwrap();
        assert!(a.finish().is_err());
    }
}
