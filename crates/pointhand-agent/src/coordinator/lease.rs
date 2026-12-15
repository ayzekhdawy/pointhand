// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Input scheduling.
//!
//! - **Foreground lease:** one holder at a time, FIFO, with priority for the
//!   front agent. It is never granted while the user is speaking or touching
//!   the keyboard or mouse, and is released after each action batch.
//! - **Window locks:** background-mode calls run in parallel only on
//!   different windows.
//!
//! The cross-process input mutex in \`pointhand-core\` stays the final guard.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::{Notify, OwnedMutexGuard};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Worker = 0,
    FrontAgent = 1,
}

#[derive(Default)]
struct LeaseState {
    holder: Option<u64>,
    /// (ticket, priority, owner)
    waiting: Vec<(u64, Priority, u64)>,
}

#[derive(Default)]
pub struct ForegroundLease {
    state: Mutex<LeaseState>,
    notify: Notify,
    tickets: AtomicU64,
    user_speaking: AtomicBool,
    physical_input: AtomicBool,
}

/// Holding this means the owner may send foreground input. Dropping it
/// releases the lease.
pub struct LeaseGuard {
    lease: Arc<ForegroundLease>,
    pub owner: u64,
}

impl Drop for LeaseGuard {
    fn drop(&mut self) {
        let mut s = self.lease.state.lock().unwrap();
        if s.holder == Some(self.owner) {
            s.holder = None;
        }
        drop(s);
        self.lease.notify.notify_waiters();
    }
}

impl ForegroundLease {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Voice activity from the sidecar (P7). Until then nothing calls it.
    pub fn set_user_speaking(&self, on: bool) {
        self.user_speaking.store(on, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    /// Real keyboard or mouse input from the user (P5 takeover).
    pub fn set_physical_input(&self, on: bool) {
        self.physical_input.store(on, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn blocked(&self) -> bool {
        self.user_speaking.load(Ordering::SeqCst) || self.physical_input.load(Ordering::SeqCst)
    }

    pub fn holder(&self) -> Option<u64> {
        self.state.lock().unwrap().holder
    }

    /// Waits for the lease. Returns None when \`cancel\` fires first.
    pub async fn acquire(
        self: &Arc<Self>,
        owner: u64,
        priority: Priority,
        cancel: &CancellationToken,
    ) -> Option<LeaseGuard> {
        let ticket = self.tickets.fetch_add(1, Ordering::SeqCst);
        self.state
            .lock()
            .unwrap()
            .waiting
            .push((ticket, priority, owner));
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut s = self.state.lock().unwrap();
                let first = s
                    .waiting
                    .iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                    .map(|w| w.0);
                if s.holder.is_none() && !self.blocked() && first == Some(ticket) {
                    s.waiting.retain(|w| w.0 != ticket);
                    s.holder = Some(owner);
                    return Some(LeaseGuard {
                        lease: self.clone(),
                        owner,
                    });
                }
            }
            tokio::select! {
                _ = cancel.cancelled() => {
                    self.state.lock().unwrap().waiting.retain(|w| w.0 != ticket);
                    self.notify.notify_waiters();
                    return None;
                }
                _ = &mut notified => {}
            }
        }
    }
}

/// One lock per target window for background-mode input.
#[derive(Default)]
pub struct WindowLocks(Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>);

impl WindowLocks {
    pub async fn lock(&self, window: i64) -> OwnedMutexGuard<()> {
        let m = self.0.lock().unwrap().entry(window).or_default().clone();
        m.lock_owned().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::time::{sleep, Instant};

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn foreground_holders_never_overlap() {
        let lease = ForegroundLease::new();
        let spans = Arc::new(Mutex::new(Vec::new()));
        let mut hs = vec![];
        for owner in 0..4u64 {
            let (lease, spans) = (lease.clone(), spans.clone());
            hs.push(tokio::spawn(async move {
                for _ in 0..3 {
                    let g = lease
                        .acquire(owner, Priority::Worker, &CancellationToken::new())
                        .await
                        .unwrap();
                    let start = Instant::now();
                    sleep(Duration::from_millis(5)).await;
                    spans.lock().unwrap().push((start, Instant::now()));
                    drop(g);
                }
            }));
        }
        for h in hs {
            h.await.unwrap();
        }
        let mut s = spans.lock().unwrap().clone();
        s.sort();
        assert_eq!(s.len(), 12);
        for w in s.windows(2) {
            assert!(w[0].1 <= w[1].0, "overlap");
        }
    }

    #[tokio::test]
    async fn front_agent_goes_first_and_blocking_holds_everyone() {
        let lease = ForegroundLease::new();
        let held = lease
            .acquire(9, Priority::Worker, &CancellationToken::new())
            .await
            .unwrap();
        let order = Arc::new(Mutex::new(vec![]));
        let (l1, o1) = (lease.clone(), order.clone());
        let w = tokio::spawn(async move {
            let _g = l1
                .acquire(1, Priority::Worker, &CancellationToken::new())
                .await
                .unwrap();
            o1.lock().unwrap().push("worker");
        });
        tokio::task::yield_now().await;
        let (l2, o2) = (lease.clone(), order.clone());
        let f = tokio::spawn(async move {
            let _g = l2
                .acquire(2, Priority::FrontAgent, &CancellationToken::new())
                .await
                .unwrap();
            o2.lock().unwrap().push("front");
        });
        tokio::task::yield_now().await;
        lease.set_user_speaking(true);
        drop(held);
        sleep(Duration::from_millis(20)).await;
        assert!(
            order.lock().unwrap().is_empty(),
            "no lease while the user speaks"
        );
        assert_eq!(lease.holder(), None);
        lease.set_user_speaking(false);
        f.await.unwrap();
        w.await.unwrap();
        assert_eq!(*order.lock().unwrap(), vec!["front", "worker"]);
        lease.set_physical_input(true);
        assert!(lease.blocked());
    }

    #[tokio::test]
    async fn cancel_while_waiting_gives_up() {
        let lease = ForegroundLease::new();
        let _held = lease
            .acquire(1, Priority::Worker, &CancellationToken::new())
            .await
            .unwrap();
        let c = CancellationToken::new();
        c.cancel();
        assert!(lease.acquire(2, Priority::Worker, &c).await.is_none());
        assert_eq!(lease.holder(), Some(1));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn same_window_serialises_different_windows_run_in_parallel() {
        let locks = Arc::new(WindowLocks::default());
        let run = |w: i64| {
            let locks = locks.clone();
            tokio::spawn(async move {
                let _g = locks.lock(w).await;
                let s = Instant::now();
                sleep(Duration::from_millis(40)).await;
                (s, Instant::now())
            })
        };
        let (a, b) = (run(1), run(1));
        let (a, b) = (a.await.unwrap(), b.await.unwrap());
        assert!(a.1 <= b.0 || b.1 <= a.0, "same window overlapped");
        let (c, d) = (run(2), run(3));
        let (c, d) = (c.await.unwrap(), d.await.unwrap());
        assert!(c.0 < d.1 && d.0 < c.1, "different windows did not overlap");
    }
}
