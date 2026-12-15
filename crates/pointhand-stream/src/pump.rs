// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! The stream engine and its background thread.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::change::{downscale, mask_cells, ChangeConfig, ChangeDetector};
use crate::encode::{encode_jpeg, scale_rgba, DEFAULT_LONG_EDGE, DEFAULT_QUALITY};
use crate::metrics::{Metrics, MetricsSnapshot};
use crate::rate::{RateConfig, RateLimiter, Why};
use crate::ring::Ring;
use crate::summary::{summarize, SummaryGate, UiSnapshot};
use crate::Rect;

/// One captured frame.
#[derive(Clone, Debug)]
pub struct Captured {
    /// Row-major RGBA8.
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Where the frame is on the screen (screen pixels).
    pub region: Rect,
    /// Areas to ignore for change detection (frame pixels): the cursor and
    /// anything PointHand draws that is not already excluded from capture.
    pub masks: Vec<Rect>,
}

/// Where frames and UI snapshots come from.
pub trait Source: Send + 'static {
    fn grab(&mut self) -> Result<Captured, String>;
    /// The foreground window's UI, when the source can read it.
    fn ui(&mut self) -> Option<UiSnapshot> {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub rate: RateConfig,
    pub change: ChangeConfig,
    /// How often the screen is sampled for changes.
    pub sample_ms: u64,
    pub long_edge: u32,
    pub quality: u8,
    /// Frames kept in memory.
    pub ring_frames: usize,
    /// Debug recording: also write frames here. None (the default) writes
    /// nothing to disk.
    pub debug_dir: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            rate: RateConfig::default(),
            change: ChangeConfig::default(),
            sample_ms: 200,
            long_edge: DEFAULT_LONG_EDGE,
            quality: DEFAULT_QUALITY,
            ring_frames: 20,
            debug_dir: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PerceptionEvent {
    Frame {
        jpeg: Arc<Vec<u8>>,
        ts: u64,
        region: Rect,
        /// Output pixels per screen pixel.
        scale: f32,
        width: u32,
        height: u32,
    },
    UiSummary {
        text: String,
        ts: u64,
    },
    ActionMarker {
        action_id: u64,
        ts: u64,
    },
}

/// Pure engine: feed it times, it returns what to send.
pub struct Pump<S: Source> {
    source: S,
    config: Config,
    detector: ChangeDetector,
    rate: RateLimiter,
    gate: SummaryGate,
    frames: Ring<PerceptionEvent>,
    metrics: Metrics,
    ui_due: bool,
    debug_seq: u64,
}

impl<S: Source> Pump<S> {
    pub fn new(source: S, config: Config) -> Self {
        Self {
            source,
            detector: ChangeDetector::new(config.change),
            rate: RateLimiter::new(config.rate),
            gate: SummaryGate::default(),
            frames: Ring::new(config.ring_frames),
            metrics: Metrics::default(),
            ui_due: true,
            debug_seq: 0,
            config,
        }
    }

    pub fn mark_action(&mut self, action_id: u64, now: u64) -> PerceptionEvent {
        self.rate.mark_action(now);
        self.ui_due = true;
        PerceptionEvent::ActionMarker { action_id, ts: now }
    }

    /// One sample: capture, maybe send a frame, maybe a UI summary.
    pub fn step(&mut self, now: u64) -> Result<Vec<PerceptionEvent>, String> {
        let started = Instant::now();
        let shot = self.source.grab()?;
        self.metrics.sample();
        let luma = downscale(&shot.rgba, shot.width, shot.height);
        let mask = mask_cells(&shot.masks, shot.width, shot.height);
        let changed = self.detector.changed(&luma, &mask);
        let mut out = Vec::new();
        if let Some(why) = self.rate.decide(now, changed) {
            let enc_start = Instant::now();
            let (px, w, h) = scale_rgba(&shot.rgba, shot.width, shot.height, self.config.long_edge);
            let jpeg = encode_jpeg(&px, w, h, self.config.quality)?;
            let encode_ms = enc_start.elapsed().as_millis() as u32;
            self.metrics.frame(
                now,
                jpeg.len(),
                started.elapsed().as_millis() as u32,
                encode_ms,
            );
            self.rate.sent(now);
            self.detector.accept(luma, mask);
            if changed || why == Why::AfterAction {
                self.ui_due = true;
            }
            self.record(&jpeg);
            let ev = PerceptionEvent::Frame {
                jpeg: Arc::new(jpeg),
                ts: now,
                region: shot.region,
                scale: if shot.width > 0 {
                    w as f32 / shot.width as f32
                } else {
                    1.0
                },
                width: w,
                height: h,
            };
            self.frames.push(ev.clone());
            out.push(ev);
        }
        if self.ui_due && self.gate.ready(now) {
            self.ui_due = false;
            if let Some(snap) = self.source.ui() {
                let text = summarize(&snap);
                if self.gate.admit(now, &text) {
                    self.metrics.summary();
                    out.push(PerceptionEvent::UiSummary { text, ts: now });
                }
            }
        }
        Ok(out)
    }

    fn record(&mut self, jpeg: &[u8]) {
        let Some(dir) = &self.config.debug_dir else {
            return;
        };
        self.debug_seq += 1;
        if std::fs::create_dir_all(dir).is_ok() {
            let _ = std::fs::write(dir.join(format!("frame-{:06}.jpg", self.debug_seq)), jpeg);
        }
    }

    pub fn latest_frame(&self) -> Option<&PerceptionEvent> {
        self.frames.latest()
    }

    pub fn frames_kept(&self) -> usize {
        self.frames.len()
    }

    pub fn metrics(&mut self, now: u64) -> MetricsSnapshot {
        self.metrics.snapshot(now)
    }

    pub fn note_dropped(&mut self) {
        self.metrics.dropped();
    }
}

#[derive(Default)]
struct Shared {
    latest: Option<PerceptionEvent>,
    metrics: MetricsSnapshot,
}

/// A running stream on its own thread. Dropping it stops the stream.
pub struct StreamHandle {
    stop: Arc<AtomicBool>,
    actions: std_mpsc::Sender<u64>,
    shared: Arc<Mutex<Shared>>,
    thread: Option<JoinHandle<()>>,
}

/// Events buffered for the reader before new ones are dropped.
pub const CHANNEL_DEPTH: usize = 32;

impl StreamHandle {
    /// Starts sampling. Events arrive on the receiver (wrap it in a
    /// ReceiverStream for a futures Stream); when the reader falls behind,
    /// new events are dropped and counted, never queued without bound.
    pub fn start<S: Source>(source: S, config: Config) -> (Self, mpsc::Receiver<PerceptionEvent>) {
        let (tx, rx) = mpsc::channel(CHANNEL_DEPTH);
        let (atx, arx) = std_mpsc::channel::<u64>();
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (stop2, shared2) = (stop.clone(), shared.clone());
        let sample = Duration::from_millis(config.sample_ms.max(20));
        let thread = std::thread::Builder::new()
            .name("pointhand-stream".into())
            .spawn(move || {
                let clock = Instant::now();
                let mut pump = Pump::new(source, config);
                let send = |pump: &mut Pump<S>, ev: PerceptionEvent| {
                    if tx.try_send(ev).is_err() {
                        pump.note_dropped();
                    }
                };
                while !stop2.load(Ordering::Acquire) {
                    let now = clock.elapsed().as_millis() as u64;
                    while let Ok(id) = arx.try_recv() {
                        let ev = pump.mark_action(id, now);
                        send(&mut pump, ev);
                    }
                    let pause = match pump.step(now) {
                        Ok(events) => {
                            for ev in events {
                                send(&mut pump, ev);
                            }
                            sample
                        }
                        // Locked or secure desktop, or a capture hiccup: wait longer.
                        Err(_) => sample * 5,
                    };
                    if let Ok(mut s) = shared2.lock() {
                        s.latest = pump.latest_frame().cloned();
                        s.metrics = pump.metrics(now);
                    }
                    if tx.is_closed() {
                        break;
                    }
                    std::thread::sleep(pause);
                }
            })
            .ok();
        (
            Self {
                stop,
                actions: atx,
                shared,
                thread,
            },
            rx,
        )
    }

    /// An action just ran: forces the after-action frames.
    pub fn mark_action(&self, action_id: u64) {
        let _ = self.actions.send(action_id);
    }

    pub fn latest_frame(&self) -> Option<PerceptionEvent> {
        self.shared.lock().ok().and_then(|s| s.latest.clone())
    }

    pub fn metrics(&self) -> MetricsSnapshot {
        self.shared
            .lock()
            .map(|s| s.metrics.clone())
            .unwrap_or_default()
    }

    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for StreamHandle {
    fn drop(&mut self) {
        self.halt();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::tests::{fill, frame};
    use crate::summary::UiElement;
    use std::collections::VecDeque;

    struct Fake {
        frames: VecDeque<Captured>,
        last: Option<Captured>,
        ui: Option<UiSnapshot>,
        ui_calls: Arc<Mutex<usize>>,
    }

    impl Source for Fake {
        fn grab(&mut self) -> Result<Captured, String> {
            if let Some(f) = self.frames.pop_front() {
                self.last = Some(f);
            }
            self.last.clone().ok_or_else(|| "no frame".into())
        }
        fn ui(&mut self) -> Option<UiSnapshot> {
            *self.ui_calls.lock().unwrap() += 1;
            self.ui.clone()
        }
    }

    const W: u32 = 320;
    const H: u32 = 180;

    fn cap(rgba: Vec<u8>) -> Captured {
        Captured {
            rgba,
            width: W,
            height: H,
            region: Rect::new(0, 0, W as i32, H as i32),
            masks: vec![],
        }
    }

    fn fake(frames: Vec<Captured>) -> (Fake, Arc<Mutex<usize>>) {
        let calls = Arc::new(Mutex::new(0));
        (
            Fake {
                frames: frames.into(),
                last: None,
                ui: Some(UiSnapshot {
                    title: "Login".into(),
                    process: "app.exe".into(),
                    focused: None,
                    elements: vec![UiElement {
                        index: 1,
                        role: "Edit".into(),
                        name: "Password".into(),
                        value: Some("s3cret".into()),
                        is_password: true,
                    }],
                }),
                ui_calls: calls.clone(),
            },
            calls,
        )
    }

    fn frames_of(evs: &[PerceptionEvent]) -> usize {
        evs.iter()
            .filter(|e| matches!(e, PerceptionEvent::Frame { .. }))
            .count()
    }

    #[test]
    fn sends_on_change_and_after_actions_only() {
        let bg = frame(W, H, [230, 230, 230]);
        let mut dialog = bg.clone();
        fill(&mut dialog, W, Rect::new(100, 50, 120, 80), [20, 20, 20]);
        let (src, _) = fake(vec![
            cap(bg.clone()),
            cap(bg.clone()),
            cap(dialog),
            cap(bg.clone()),
        ]);
        let mut p = Pump::new(src, Config::default());
        assert_eq!(frames_of(&p.step(0).unwrap()), 1, "first frame");
        assert_eq!(frames_of(&p.step(200).unwrap()), 0, "unchanged");
        assert_eq!(frames_of(&p.step(1200).unwrap()), 1, "dialog");
        // Back to the background is a change too, but under the 1 fps cap.
        assert_eq!(frames_of(&p.step(1400).unwrap()), 0);
        let marker = p.mark_action(9, 1500);
        assert_eq!(
            marker,
            PerceptionEvent::ActionMarker {
                action_id: 9,
                ts: 1500
            }
        );
        assert_eq!(frames_of(&p.step(1650).unwrap()), 1, "+150 ms");
        assert_eq!(frames_of(&p.step(1900).unwrap()), 0);
        assert_eq!(frames_of(&p.step(2100).unwrap()), 1, "+600 ms");
        let m = p.metrics(2100);
        assert_eq!(m.frames_total, 4);
        assert!(m.bytes_per_min > 0);
        match p.latest_frame() {
            Some(PerceptionEvent::Frame {
                jpeg, width, scale, ..
            }) => {
                assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
                assert_eq!(*width, W);
                assert_eq!(*scale, 1.0);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn frames_are_scaled_and_kept_in_a_bounded_ring() {
        let mut big = Vec::new();
        for i in 0..30u8 {
            let mut f = frame(W, H, [i * 8, 0, 0]);
            fill(&mut f, W, Rect::new(0, 0, 4, 4), [255, 255, 255]);
            big.push(cap(f));
        }
        let (src, _) = fake(big);
        let cfg = Config {
            long_edge: 160,
            ring_frames: 5,
            ..Default::default()
        };
        let mut p = Pump::new(src, cfg);
        for i in 0..30u64 {
            p.step(i * 1000).unwrap();
        }
        assert_eq!(p.frames_kept(), 5);
        match p.latest_frame() {
            Some(PerceptionEvent::Frame {
                width,
                height,
                scale,
                ..
            }) => {
                assert_eq!((*width, *height), (160, 90));
                assert_eq!(*scale, 0.5);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn summaries_follow_changes_and_hide_passwords() {
        let bg = frame(W, H, [230, 230, 230]);
        let (src, calls) = fake(vec![cap(bg)]);
        let mut p = Pump::new(src, Config::default());
        let evs = p.step(0).unwrap();
        let text = evs
            .iter()
            .find_map(|e| match e {
                PerceptionEvent::UiSummary { text, .. } => Some(text.clone()),
                _ => None,
            })
            .expect("summary with the first frame");
        assert!(!text.contains("s3cret"));
        assert!(text.contains("(password, hidden)"));
        // Nothing changes: the UI is not read again.
        for t in 1..20 {
            p.step(t * 200).unwrap();
        }
        assert_eq!(
            *calls.lock().unwrap(),
            1,
            "a heartbeat frame does not re-read the UI"
        );
    }

    #[test]
    fn nothing_is_written_to_disk_unless_debug_recording_is_on() {
        let dir = std::env::temp_dir().join(format!("ph-stream-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bg = frame(W, H, [230, 230, 230]);
        let mut f2 = bg.clone();
        fill(&mut f2, W, Rect::new(10, 10, 50, 50), [0, 0, 0]);
        let (src, _) = fake(vec![cap(bg.clone()), cap(f2.clone())]);
        let mut p = Pump::new(src, Config::default());
        p.step(0).unwrap();
        p.step(1000).unwrap();
        assert!(!dir.exists(), "wrote without debug recording");
        let (src, _) = fake(vec![cap(bg), cap(f2)]);
        let mut p = Pump::new(
            src,
            Config {
                debug_dir: Some(dir.clone()),
                ..Default::default()
            },
        );
        p.step(0).unwrap();
        p.step(1000).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_thread_streams_and_stops() {
        let bg = frame(W, H, [230, 230, 230]);
        let (src, _) = fake(vec![cap(bg)]);
        let cfg = Config {
            sample_ms: 20,
            ..Default::default()
        };
        let (h, mut rx) = StreamHandle::start(src, cfg);
        h.mark_action(1);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got_frame = false;
        let mut got_marker = false;
        while Instant::now() < deadline && !(got_frame && got_marker) {
            match rx.try_recv() {
                Ok(PerceptionEvent::Frame { .. }) => got_frame = true,
                Ok(PerceptionEvent::ActionMarker { action_id: 1, .. }) => got_marker = true,
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        assert!(got_frame && got_marker);
        assert!(h.latest_frame().is_some());
        assert!(h.is_running());
        h.stop();
    }
}
