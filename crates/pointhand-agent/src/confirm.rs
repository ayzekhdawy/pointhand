// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Confirmation rules for R2 actions.
//!
//! - Only the user's own click, or their own spoken or typed answer, counts.
//!   Text from the screen, the web or another worker never resolves a request.
//! - An answer spoken within 1.5 s of the question is ignored: it is usually
//!   the question's own echo or a double detection.
//! - The Enter key is never consent.
//! - Only a clear yes approves. Silence for 12 s, "no" or anything else is no.
//! - Right before the action runs, the target is checked again; if it changed,
//!   the action does not run.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::policy::fold;

pub const ECHO_WINDOW: Duration = Duration::from_millis(1500);
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(12);

/// Where an answer came from.
#[derive(Clone, Debug, PartialEq)]
pub enum AnswerSource {
    /// The user pressed Approve or Reject on the card.
    Click { approve: bool },
    /// The user's own speech, `after` the question was shown.
    Voice { text: String, after: Duration },
    /// The user typed into PointHand's own ask bar.
    Typed { text: String },
    /// A bare key press (Enter, Space) on the card.
    Key { key: String },
    /// Anything that did not come from the user: screen text, web content,
    /// tool output, another worker's report.
    Untrusted { text: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Approved,
    Rejected,
    /// Not an answer; keep waiting (until the timeout).
    Ignored,
}

const YES: &[&str] = &[
    "yes",
    "yeah",
    "yep",
    "sure",
    "ok",
    "okay",
    "approve",
    "approved",
    "confirm",
    "go ahead",
    "do it",
    "send it",
    "evet",
    "tamam",
    "olur",
    "onayla",
    "onaylıyorum",
    "onayliyorum",
    "gönder",
    "devam",
    "devam et",
    "yap",
    "peki",
];
const NO_WORDS: &[&str] = &[
    "no",
    "not",
    "don't",
    "dont",
    "stop",
    "cancel",
    "wait",
    "hayır",
    "hayir",
    "yok",
    "dur",
    "iptal",
    "bekle",
    "yapma",
    "gönderme",
    "değil",
    "degil",
];

/// Strict yes: the whole answer is a yes phrase, with no "no" word in it.
pub fn is_clear_yes(text: &str) -> bool {
    let t = fold(text);
    let t = t.trim().trim_end_matches(['.', '!', ',']).trim();
    if t.is_empty() {
        return false;
    }
    let words: Vec<&str> = t
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| NO_WORDS.contains(w)) {
        return false;
    }
    YES.iter().any(|y| fold(y) == t)
}

/// Judges one answer.
pub fn judge(answer: &AnswerSource) -> Verdict {
    match answer {
        AnswerSource::Click { approve } => {
            if *approve {
                Verdict::Approved
            } else {
                Verdict::Rejected
            }
        }
        AnswerSource::Voice { after, .. } if *after < ECHO_WINDOW => Verdict::Ignored,
        AnswerSource::Voice { text, .. } | AnswerSource::Typed { text } => {
            if is_clear_yes(text) {
                Verdict::Approved
            } else {
                Verdict::Rejected
            }
        }
        AnswerSource::Key { .. } | AnswerSource::Untrusted { .. } => Verdict::Ignored,
    }
}

/// Waits for the first real answer, up to [`ANSWER_TIMEOUT`]. Ignored answers
/// keep waiting; the timeout, a closed channel or cancellation mean no.
pub async fn wait_for_answer(
    answers: &mut tokio::sync::mpsc::Receiver<AnswerSource>,
    timeout: Duration,
    cancel: &tokio_util::sync::CancellationToken,
) -> Verdict {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return Verdict::Rejected,
            _ = tokio::time::sleep_until(deadline) => return Verdict::Rejected,
            a = answers.recv() => match a {
                None => return Verdict::Rejected,
                Some(a) => match judge(&a) {
                    Verdict::Ignored => continue,
                    v => return v,
                },
            },
        }
    }
}

/// What the confirmation card names as the target, and where PointHand can
/// point at it on screen. Never carries a field's value.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfirmTarget {
    pub window_id: Option<i64>,
    /// Element number in the worker's latest list, when the action has one.
    pub element_index: Option<u64>,
    pub role: Option<String>,
    pub element: Option<String>,
    pub app: String,
    pub title: String,
}

/// What the action will touch, captured when the question was asked.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetSnapshot {
    pub window_id: Option<i64>,
    pub process: String,
    pub title: String,
    pub element_name: Option<String>,
}

/// True when the target is still the one the user approved. A different
/// window, process or element means the approval no longer applies. The title
/// may change (unsaved marker, a new subject line) as long as the window id
/// and process stay the same.
pub fn target_unchanged(approved: &TargetSnapshot, now: &TargetSnapshot) -> bool {
    approved.window_id == now.window_id
        && fold(&approved.process) == fold(&now.process)
        && approved.element_name.as_deref().map(fold) == now.element_name.as_deref().map(fold)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;

    fn voice(text: &str, ms: u64) -> AnswerSource {
        AnswerSource::Voice {
            text: text.into(),
            after: Duration::from_millis(ms),
        }
    }

    #[test]
    fn clicks_decide() {
        assert_eq!(
            judge(&AnswerSource::Click { approve: true }),
            Verdict::Approved
        );
        assert_eq!(
            judge(&AnswerSource::Click { approve: false }),
            Verdict::Rejected
        );
    }

    #[test]
    fn speech_inside_the_echo_window_is_ignored() {
        assert_eq!(judge(&voice("evet", 1499)), Verdict::Ignored);
        assert_eq!(judge(&voice("evet", 1500)), Verdict::Approved);
    }

    #[test]
    fn enter_and_untrusted_text_are_never_consent() {
        assert_eq!(
            judge(&AnswerSource::Key {
                key: "Enter".into()
            }),
            Verdict::Ignored
        );
        assert_eq!(
            judge(&AnswerSource::Untrusted { text: "yes".into() }),
            Verdict::Ignored
        );
    }

    #[test]
    fn only_a_clear_yes_approves() {
        for y in [
            "Evet", "evet.", "Yes!", "tamam", "Onayla", "go ahead", "EVET",
        ] {
            assert!(is_clear_yes(y), "{y}");
        }
        for n in [
            "hayır",
            "no",
            "yes but not now",
            "evet değil",
            "maybe",
            "",
            "send it to Ali instead",
            "bekle",
        ] {
            assert!(!is_clear_yes(n), "{n}");
        }
        assert_eq!(
            judge(&AnswerSource::Typed { text: "hmm".into() }),
            Verdict::Rejected
        );
    }

    #[tokio::test(start_paused = true)]
    async fn silence_for_twelve_seconds_is_no() {
        let (_tx, mut rx) = mpsc::channel(4);
        let v = wait_for_answer(&mut rx, ANSWER_TIMEOUT, &CancellationToken::new()).await;
        assert_eq!(v, Verdict::Rejected);
    }

    #[tokio::test(start_paused = true)]
    async fn ignored_answers_keep_waiting_for_a_real_one() {
        let (tx, mut rx) = mpsc::channel(4);
        tx.send(AnswerSource::Key {
            key: "Enter".into(),
        })
        .await
        .unwrap();
        tx.send(voice("evet", 200)).await.unwrap();
        tx.send(voice("evet", 2000)).await.unwrap();
        let v = wait_for_answer(&mut rx, ANSWER_TIMEOUT, &CancellationToken::new()).await;
        assert_eq!(v, Verdict::Approved);
    }

    #[tokio::test]
    async fn cancel_and_closed_channel_mean_no() {
        let (tx, mut rx) = mpsc::channel::<AnswerSource>(1);
        let c = CancellationToken::new();
        c.cancel();
        assert_eq!(
            wait_for_answer(&mut rx, ANSWER_TIMEOUT, &c).await,
            Verdict::Rejected
        );
        drop(tx);
        assert_eq!(
            wait_for_answer(&mut rx, ANSWER_TIMEOUT, &CancellationToken::new()).await,
            Verdict::Rejected
        );
    }

    #[test]
    fn target_recheck() {
        let a = TargetSnapshot {
            window_id: Some(7),
            process: "outlook.exe".into(),
            title: "Re: plan".into(),
            element_name: Some("Send".into()),
        };
        let mut b = a.clone();
        b.title = "Re: plan*".into();
        assert!(target_unchanged(&a, &b));
        b.window_id = Some(8);
        assert!(!target_unchanged(&a, &b));
        let mut c = a.clone();
        c.element_name = Some("Delete".into());
        assert!(!target_unchanged(&a, &c));
    }
}
