// SPDX-License-Identifier: Apache-2.0
//! `ph say`: speak aloud with the local Turkish voice (Piper, installed with
//! PointHand's voice models). Returns at once; `ph stop` silences it.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// Each say gets a number; a newer say or a stop makes older ones drop out.
static TURN: AtomicU64 = AtomicU64::new(0);
/// Sentences wait here so they play in order, one after another.
static LINE: Mutex<()> = Mutex::new(());

fn models() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(base.join("com.pointhand.app").join("voice-models"))
}

fn piper() -> Option<(PathBuf, PathBuf)> {
    let m = models()?;
    let exe = m.join("piper-runtime").join("piper").join("piper.exe");
    let voice = m.join("voice-tr").join("voice.onnx");
    (exe.is_file() && voice.is_file()).then_some((exe, voice))
}

/// Queues `text` to be spoken after what is already being said.
pub fn say(text: &str) -> Result<String, String> {
    let (exe, voice) = piper().ok_or("the Turkish voice is not installed (PointHand voice models)")?;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err("nothing to say".into());
    }
    let turn = TURN.load(Ordering::SeqCst);
    let n = text.chars().count();
    std::thread::spawn(move || {
        let wav = crate::client::home().join(format!("say-{}.wav", std::process::id() as u64 ^ rand_ish()));
        if render(&exe, &voice, &text, &wav).is_ok() {
            let _line = LINE.lock().unwrap();
            if TURN.load(Ordering::SeqCst) == turn {
                os::play_blocking(&wav);
            }
        }
        let _ = std::fs::remove_file(&wav);
    });
    Ok(format!("speaking ({n} chars)"))
}

fn rand_ish() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or_default()
}

fn render(exe: &PathBuf, voice: &PathBuf, text: &str, wav: &PathBuf) -> Result<(), String> {
    let mut cmd = Command::new(exe);
    cmd.arg("--model")
        .arg(voice)
        .arg("--output_file")
        .arg(wav)
        .arg("--quiet")
        .current_dir(exe.parent().unwrap_or(exe))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(format!("{text}\n").as_bytes());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    status.success().then_some(()).ok_or_else(|| "piper failed".into())
}

/// Silences speech now and drops what was queued.
pub fn stop() -> bool {
    TURN.fetch_add(1, Ordering::SeqCst);
    os::silence()
}

#[cfg(windows)]
mod os {
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_NODEFAULT, SND_SYNC};

    pub fn play_blocking(wav: &Path) {
        let wide: Vec<u16> = wav
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = PlaySoundW(PCWSTR(wide.as_ptr()), None, SND_FILENAME | SND_SYNC | SND_NODEFAULT);
        }
    }

    pub fn silence() -> bool {
        unsafe { PlaySoundW(PCWSTR::null(), None, Default::default()).as_bool() }
    }
}

#[cfg(not(windows))]
mod os {
    pub fn play_blocking(_: &std::path::Path) {}
    pub fn silence() -> bool {
        false
    }
}
