// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! PipecatBridge: the WebSocket server on 127.0.0.1 that the voice sidecar
//! connects to.
//!
//! The sidecar proves itself with the one-time token PointHand put in its
//! environment (a new token for every process; the same process may
//! reconnect with it after a blip). A wrong token gets a fatal error and the
//! socket closes. Tool calls go to the FrontAgent; events update the
//! foreground lease and the voice state; worker news is voiced at pauses.

use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, watch};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use super::front::{FrontAgent, Notes};
use super::protocol::{self, FromSidecar, VoiceEvent};
use crate::confirm::AnswerSource;
use crate::coordinator::CoordinatorEvent;

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// What the minibar shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum VoiceState {
    Off,
    Connecting,
    Listening,
    Thinking,
    Acting,
    Paused,
    /// Wake word on: waiting for "Hey Point".
    Sleeping,
    Error {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
}

struct Inner {
    port: u16,
    token: Mutex<String>,
    session: Mutex<Value>,
    front: Arc<FrontAgent>,
    notes: Notes,
    out: Mutex<Option<(u64, mpsc::UnboundedSender<Message>)>>,
    connections: AtomicUsize,
    events: broadcast::Sender<VoiceEvent>,
    state: watch::Sender<VoiceState>,
    assistant_speaking: AtomicBool,
    muted: AtomicBool,
    /// Wake word on and not addressed: the model hears silence.
    asleep: AtomicBool,
    active_tools: AtomicUsize,
    /// Open confirmation cards and when they were shown, newest last.
    asked: Mutex<Vec<(u64, tokio::time::Instant)>>,
    /// Dictated utterances, typed one after another in order.
    dictation: mpsc::UnboundedSender<String>,
    shutdown: CancellationToken,
}

#[derive(Clone)]
pub struct PipecatBridge {
    inner: Arc<Inner>,
}

impl PipecatBridge {
    /// Listens on a random loopback port. session is the config the sidecar
    /// gets after hello (provider, model, key, prompt, tools).
    pub async fn bind(front: Arc<FrontAgent>, session: Value) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let (dictation_tx, dictation_rx) = mpsc::unbounded_channel();
        let inner = Arc::new(Inner {
            port,
            token: Mutex::new(String::new()),
            session: Mutex::new(session),
            front,
            notes: Notes::default(),
            out: Mutex::new(None),
            connections: AtomicUsize::new(0),
            events: broadcast::channel(256).0,
            state: watch::channel(VoiceState::Off).0,
            assistant_speaking: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            asleep: AtomicBool::new(false),
            active_tools: AtomicUsize::new(0),
            asked: Mutex::new(Vec::new()),
            dictation: dictation_tx,
            shutdown: CancellationToken::new(),
        });
        tokio::spawn(accept_loop(inner.clone(), listener));
        tokio::spawn(dictation_loop(inner.clone(), dictation_rx));
        tokio::spawn(news_loop(inner.clone()));
        Ok(Self { inner })
    }

    pub fn port(&self) -> u16 {
        self.inner.port
    }

    /// A new token for the next sidecar process; the old one stops working.
    pub fn rotate_token(&self) -> String {
        let token = protocol::new_token();
        *self.inner.token.lock().unwrap() = token.clone();
        self.inner.state.send_replace(VoiceState::Connecting);
        token
    }

    pub fn set_session(&self, session: Value) {
        *self.inner.session.lock().unwrap() = session;
    }

    pub fn subscribe(&self) -> broadcast::Receiver<VoiceEvent> {
        self.inner.events.subscribe()
    }

    pub fn state(&self) -> watch::Receiver<VoiceState> {
        self.inner.state.subscribe()
    }

    pub fn connected(&self) -> bool {
        self.inner.out.lock().unwrap().is_some()
    }

    pub fn set_error(&self, message: &str) {
        self.inner.state.send_replace(VoiceState::Error {
            message: message.into(),
            code: None,
        });
    }

    pub fn set_off(&self) {
        self.inner.state.send_replace(VoiceState::Off);
    }

    pub fn send_frame(&self, jpeg: &[u8], width: u32, height: u32) -> bool {
        if jpeg.is_empty() || jpeg.len() > protocol::MAX_FRAME_BYTES {
            return false;
        }
        send(
            &self.inner,
            Message::text(protocol::frame_header(width, height, jpeg.len())),
        ) && send(&self.inner, Message::binary(jpeg.to_vec()))
    }

    pub fn mute(&self, on: bool) -> bool {
        self.inner.muted.store(on, Ordering::SeqCst);
        update_state(&self.inner);
        send(
            &self.inner,
            Message::text(protocol::control(if on { "mute" } else { "unmute" }, None)),
        )
    }

    /// Double Escape / Stop: cut the voice now.
    pub fn stop_speaking(&self) -> bool {
        self.inner.front.interrupted();
        send(
            &self.inner,
            Message::text(protocol::control("stop_speaking", None)),
        )
    }

    pub fn notify(&self, text: &str) -> bool {
        send(
            &self.inner,
            Message::text(protocol::control("notify", Some(text))),
        )
    }

    /// Asks the sidecar to exit and stops listening.
    pub fn shutdown(&self) {
        send(
            &self.inner,
            Message::text(protocol::control("shutdown", None)),
        );
        self.inner.shutdown.cancel();
        *self.inner.out.lock().unwrap() = None;
        self.inner.state.send_replace(VoiceState::Off);
    }
}

fn send(inner: &Inner, msg: Message) -> bool {
    match inner.out.lock().unwrap().as_ref() {
        Some((_, tx)) => tx.send(msg).is_ok(),
        None => false,
    }
}

fn update_state(inner: &Inner) {
    let state = if inner.out.lock().unwrap().is_none() {
        match &*inner.state.borrow() {
            VoiceState::Off => VoiceState::Off,
            VoiceState::Error { message, code } => VoiceState::Error {
                message: message.clone(),
                code: code.clone(),
            },
            _ => VoiceState::Connecting,
        }
    } else if inner.muted.load(Ordering::SeqCst) {
        VoiceState::Paused
    } else if inner.active_tools.load(Ordering::SeqCst) > 0 {
        VoiceState::Acting
    } else if inner.asleep.load(Ordering::SeqCst)
        && !inner.assistant_speaking.load(Ordering::SeqCst)
    {
        VoiceState::Sleeping
    } else if inner.front.user_speaking() || inner.assistant_speaking.load(Ordering::SeqCst) {
        VoiceState::Listening
    } else if matches!(*inner.state.borrow(), VoiceState::Thinking) {
        VoiceState::Thinking
    } else {
        VoiceState::Listening
    };
    inner.state.send_if_modified(|s| {
        if *s == state {
            false
        } else {
            *s = state;
            true
        }
    });
}

fn flush_notes(inner: &Inner) {
    if inner.out.lock().unwrap().is_none() {
        return;
    }
    if let Some(text) = inner.notes.take_if_idle(
        inner.front.user_speaking(),
        inner.assistant_speaking.load(Ordering::SeqCst),
    ) {
        send(
            inner,
            Message::text(protocol::control("notify", Some(&text))),
        );
    }
}

async fn accept_loop(inner: Arc<Inner>, listener: TcpListener) {
    loop {
        let accepted = tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            a = listener.accept() => a,
        };
        let Ok((stream, peer)) = accepted else {
            continue;
        };
        if !peer.ip().is_loopback() {
            continue;
        }
        tokio::spawn(serve(inner.clone(), stream, peer));
    }
}

async fn news_loop(inner: Arc<Inner>) {
    let mut rx = inner.front.coordinator().subscribe();
    loop {
        let event = tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            e = rx.recv() => e,
        };
        match event {
            Ok(e) => {
                match &e {
                    CoordinatorEvent::ConfirmationRequested { id, .. } => {
                        let mut asked = inner.asked.lock().unwrap();
                        asked.push((*id, tokio::time::Instant::now()));
                        if asked.len() > 32 {
                            asked.remove(0);
                        }
                    }
                    CoordinatorEvent::ConfirmationResolved { id, .. } => {
                        inner.asked.lock().unwrap().retain(|(a, _)| a != id);
                    }
                    _ => {}
                }
                inner.notes.push_event(&e);
                flush_notes(&inner);
            }
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(protocol::MAX_TEXT_BYTES + 1024))
        .max_frame_size(Some(protocol::MAX_TEXT_BYTES + 1024))
}

async fn serve(inner: Arc<Inner>, stream: TcpStream, _peer: SocketAddr) {
    let Ok(ws) = tokio_tungstenite::accept_async_with_config(stream, Some(ws_config())).await
    else {
        return;
    };
    let (mut sink, mut source) = ws.split();
    let hello = tokio::time::timeout(HELLO_TIMEOUT, source.next()).await;
    let ok = match hello {
        Ok(Some(Ok(Message::Text(text)))) => match protocol::parse(text.as_str()) {
            Ok(FromSidecar::Hello { token, role }) => {
                role == "voice" && protocol::token_matches(&inner.token.lock().unwrap(), &token)
            }
            _ => false,
        },
        _ => false,
    };
    if !ok {
        let _ = sink
            .send(Message::text(protocol::error("unknown token", true)))
            .await;
        let _ = sink.close().await;
        return;
    }
    let session = inner.session.lock().unwrap().clone();
    if sink
        .send(Message::text(protocol::config(&session)))
        .await
        .is_err()
    {
        return;
    }
    let id = inner.connections.fetch_add(1, Ordering::SeqCst) as u64;
    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
    *inner.out.lock().unwrap() = Some((id, tx.clone()));
    update_state(&inner);
    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sink.send(msg).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });
    loop {
        let next = tokio::select! {
            _ = inner.shutdown.cancelled() => break,
            n = source.next() => n,
        };
        let text = match next {
            Some(Ok(Message::Text(t))) => t,
            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
            Some(Ok(_)) => continue,
        };
        match protocol::parse(text.as_str()) {
            Ok(FromSidecar::ToolCall {
                call_id,
                name,
                args,
            }) => {
                let inner = inner.clone();
                let tx = tx.clone();
                tokio::spawn(async move {
                    inner.active_tools.fetch_add(1, Ordering::SeqCst);
                    update_state(&inner);
                    let result = inner.front.handle(&name, args).await;
                    inner.active_tools.fetch_sub(1, Ordering::SeqCst);
                    update_state(&inner);
                    let _ = tx.send(Message::text(protocol::tool_result(&call_id, &result)));
                });
            }
            Ok(FromSidecar::Event(event)) => on_event(&inner, event),
            Ok(FromSidecar::Hello { .. }) | Err(_) => {}
        }
    }
    {
        let mut out = inner.out.lock().unwrap();
        if matches!(out.as_ref(), Some((current, _)) if *current == id) {
            *out = None;
        }
    }
    drop(tx);
    writer.abort();
    if inner.front.user_speaking() {
        inner.front.set_user_speaking(false);
    }
    update_state(&inner);
}

/// The user's own words can answer the newest open card ("evet", "no").
/// PointHand judges the transcript itself (strict yes, echo window); the
/// model never answers. Ignored while the assistant is speaking, so its own
/// voice picked up by the microphone cannot approve anything.
fn answer_by_voice(inner: &Inner, text: &str) {
    if inner.assistant_speaking.load(Ordering::SeqCst) || text.trim().is_empty() {
        return;
    }
    let newest = inner.asked.lock().unwrap().last().copied();
    if let Some((id, shown)) = newest {
        let answer = AnswerSource::Voice {
            text: text.to_string(),
            after: shown.elapsed(),
        };
        if inner.front.coordinator().answer_confirmation(id, answer) {
            inner.asked.lock().unwrap().retain(|(a, _)| *a != id);
        }
    }
}

fn dictating(inner: &Inner) -> bool {
    inner
        .session
        .lock()
        .unwrap()
        .get("mode")
        .and_then(Value::as_str)
        == Some("dictation")
}

fn dictation_language(inner: &Inner) -> String {
    let session = inner.session.lock().unwrap();
    session
        .pointer("/local/language")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// Types dictated utterances in order, a space between them unless the last
/// one ended a line. A refused or declined one is reported to the UI.
async fn dictation_loop(inner: Arc<Inner>, mut rx: mpsc::UnboundedReceiver<String>) {
    let mut after_line = true;
    loop {
        let text = tokio::select! {
            _ = inner.shutdown.cancelled() => break,
            next = rx.recv() => match next { Some(t) => t, None => break },
        };
        let clean = super::dictation::cleanup(&text, &dictation_language(&inner));
        if clean.is_empty() {
            continue;
        }
        let typed = if after_line {
            clean
        } else {
            format!(" {clean}")
        };
        let outcome = inner.front.dictate(&typed).await;
        if outcome.get("ok").and_then(Value::as_bool) == Some(true) {
            after_line = typed.ends_with('\n');
            continue;
        }
        let code = if outcome.get("refused").is_some() {
            "dictation_refused"
        } else if outcome.get("declined").is_some() {
            "dictation_declined"
        } else {
            "dictation_failed"
        };
        let message = outcome
            .get("reason")
            .or_else(|| outcome.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("The text was not typed.")
            .to_string();
        let _ = inner.events.send(VoiceEvent::Error {
            message,
            fatal: false,
            code: Some(code.into()),
        });
    }
}

fn on_event(inner: &Inner, event: VoiceEvent) {
    match &event {
        VoiceEvent::UserSpeaking(on) => {
            inner.front.set_user_speaking(*on);
            if !*on {
                inner.state.send_replace(VoiceState::Thinking);
            }
        }
        VoiceEvent::AssistantSpeaking(on) => {
            inner.assistant_speaking.store(*on, Ordering::SeqCst);
            if *on && matches!(*inner.state.borrow(), VoiceState::Thinking) {
                inner.state.send_replace(VoiceState::Listening);
            }
        }
        VoiceEvent::Interrupted => inner.front.interrupted(),
        // Spoken stop: actions still waiting for the turn end are dropped here;
        // the app stops the action in flight and every task.
        VoiceEvent::StopRequested => inner.front.interrupted(),
        VoiceEvent::Wake | VoiceEvent::ListeningStopped => {
            inner.asleep.store(false, Ordering::SeqCst)
        }
        VoiceEvent::Sleeping => inner.asleep.store(true, Ordering::SeqCst),
        // While dictating, words are text to type, never an answer to a card.
        VoiceEvent::TranscriptFinal(text) if dictating(inner) => {
            let _ = inner.dictation.send(text.clone());
        }
        VoiceEvent::TranscriptFinal(text) => answer_by_voice(inner, text),
        VoiceEvent::Error {
            message,
            fatal: true,
            code,
        } => {
            inner.state.send_replace(VoiceState::Error {
                message: message.clone(),
                code: code.clone(),
            });
        }
        _ => {}
    }
    if !matches!(*inner.state.borrow(), VoiceState::Error { .. }) {
        update_state(inner);
    }
    flush_notes(inner);
    let _ = inner.events.send(event);
}
