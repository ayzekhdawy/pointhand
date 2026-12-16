// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Starts and watches the voice sidecar process.
//!
//! Every start gets a fresh one-time token and the bridge's port through the
//! environment. A sidecar that exits is restarted with backoff; after
//! max_restarts quick failures in a row the supervisor gives up and reports
//! an error. A run that stayed up for healthy_after resets the count. Stop
//! kills the process; the child is also killed when its handle is dropped.

use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use super::bridge::{PipecatBridge, VoiceState};

pub type ExitFuture = Pin<Box<dyn Future<Output = Option<i32>> + Send>>;

/// Starts one sidecar process. The future resolves when it exits; cancelling
/// kill must end the process.
/// Exit codes after which a restart cannot help: PointHand refused the
/// sidecar (2), its sessions kept dropping (4), or the local mode cannot
/// start (6, for example Ollama is not running). The sidecar has already
/// sent the reason as an error event.
pub const FINAL_EXIT_CODES: &[i32] = &[2, 4, 6];

pub trait Spawner: Send + Sync + 'static {
    fn spawn(&self, port: u16, token: &str, kill: CancellationToken) -> io::Result<ExitFuture>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SupervisorState {
    Starting,
    Running { restarts: u32 },
    Restarting { attempt: u32 },
    Failed { message: String },
    Stopped,
}

#[derive(Clone, Debug)]
pub struct RestartPolicy {
    pub max_restarts: u32,
    pub backoff: Vec<Duration>,
    pub healthy_after: Duration,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self {
            max_restarts: 3,
            backoff: vec![
                Duration::from_secs(1),
                Duration::from_secs(2),
                Duration::from_secs(4),
            ],
            healthy_after: Duration::from_secs(60),
        }
    }
}

pub struct Supervisor {
    stop: CancellationToken,
    state: watch::Receiver<SupervisorState>,
}

impl Supervisor {
    pub fn start(spawner: Arc<dyn Spawner>, bridge: PipecatBridge, policy: RestartPolicy) -> Self {
        let stop = CancellationToken::new();
        let (tx, state) = watch::channel(SupervisorState::Starting);
        tokio::spawn(run(spawner, bridge, policy, stop.clone(), tx));
        Self { stop, state }
    }

    pub fn state(&self) -> watch::Receiver<SupervisorState> {
        self.state.clone()
    }

    pub fn stop(&self) {
        self.stop.cancel();
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

async fn run(
    spawner: Arc<dyn Spawner>,
    bridge: PipecatBridge,
    policy: RestartPolicy,
    stop: CancellationToken,
    state: watch::Sender<SupervisorState>,
) {
    let mut failures: u32 = 0;
    let mut restarts: u32 = 0;
    loop {
        let token = bridge.rotate_token();
        let kill = stop.child_token();
        let started = tokio::time::Instant::now();
        let exit = match spawner.spawn(bridge.port(), &token, kill.clone()) {
            Ok(exit) => {
                state.send_replace(SupervisorState::Running { restarts });
                tokio::select! {
                    _ = stop.cancelled() => None,
                    code = exit => Some(code),
                }
            }
            Err(_) => Some(None),
        };
        kill.cancel();
        let Some(code) = exit else {
            bridge.shutdown();
            state.send_replace(SupervisorState::Stopped);
            return;
        };
        if code.is_some_and(|c| FINAL_EXIT_CODES.contains(&c)) {
            let reported = match &*bridge.state().borrow() {
                VoiceState::Error { message, .. } => Some(message.clone()),
                _ => None,
            };
            let message = reported.unwrap_or_else(|| {
                let m = "Voice could not start. Check Settings → Sound → Voice.".to_string();
                bridge.set_error(&m);
                m
            });
            state.send_replace(SupervisorState::Failed { message });
            return;
        }
        if started.elapsed() >= policy.healthy_after {
            failures = 0;
        }
        failures += 1;
        if failures > policy.max_restarts {
            let message =
                "Voice stopped working. Turn it off and on again, or check Settings → Sound → Voice.";
            bridge.set_error(message);
            state.send_replace(SupervisorState::Failed {
                message: message.into(),
            });
            return;
        }
        restarts += 1;
        state.send_replace(SupervisorState::Restarting { attempt: failures });
        let wait = policy
            .backoff
            .get((failures - 1) as usize)
            .or(policy.backoff.last())
            .copied()
            .unwrap_or(Duration::from_secs(1));
        tokio::select! {
            _ = stop.cancelled() => {
                bridge.shutdown();
                state.send_replace(SupervisorState::Stopped);
                return;
            }
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

/// How to start the sidecar: the bundled Python (P7d) or, in development,
/// uv run in the voice folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

/// Environment variables never passed to the sidecar: keys reach it only in
/// the config message.
pub fn is_secret_env(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL"]
        .iter()
        .any(|w| n.contains(w))
}

pub struct ProcessSpawner {
    pub launch: Launch,
}

impl Spawner for ProcessSpawner {
    fn spawn(&self, port: u16, token: &str, kill: CancellationToken) -> io::Result<ExitFuture> {
        let mut cmd = tokio::process::Command::new(&self.launch.program);
        cmd.args(&self.launch.args)
            .env_clear()
            .envs(std::env::vars().filter(|(k, _)| !is_secret_env(k)))
            .env("POINTHAND_VOICE_PORT", port.to_string())
            .env("POINTHAND_VOICE_TOKEN", token)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        if let Some(cwd) = &self.launch.cwd {
            cmd.current_dir(cwd);
        }
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn()?;
        Ok(Box::pin(async move {
            tokio::select! {
                status = child.wait() => status.ok().and_then(|s| s.code()),
                _ = kill.cancelled() => {
                    let _ = child.kill().await;
                    None
                }
            }
        }))
    }
}
