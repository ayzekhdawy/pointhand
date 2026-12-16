// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Finding and running adb.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::{PhoneError, Result};

/// What one adb call printed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdbOutput {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl AdbOutput {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Runs adb with arguments. The real one starts a process; tests use a fake.
pub trait AdbRunner: Send + Sync {
    fn run(&self, args: &[String], timeout: Duration) -> Result<AdbOutput>;
}

impl AdbRunner for Box<dyn AdbRunner> {
    fn run(&self, args: &[String], timeout: Duration) -> Result<AdbOutput> {
        (**self).run(args, timeout)
    }
}

/// The environment adb discovery reads, so tests can supply their own.
pub trait Env {
    fn var(&self, name: &str) -> Option<String>;
    fn is_file(&self, path: &Path) -> bool;
}

/// The real process environment.
pub struct OsEnv;

impl Env for OsEnv {
    fn var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.trim().is_empty())
    }
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
}

fn exe(windows: bool) -> &'static str {
    if windows {
        "adb.exe"
    } else {
        "adb"
    }
}

/// The folder where PointHand puts platform-tools it downloads itself.
pub fn own_platform_tools(env: &dyn Env) -> Option<PathBuf> {
    env.var("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("PointHand").join("platform-tools"))
        .or_else(|| {
            env.var("HOME").map(|h| {
                PathBuf::from(h)
                    .join(".local")
                    .join("share")
                    .join("pointhand")
                    .join("platform-tools")
            })
        })
}

/// Where adb is, in order: POINTHAND_ADB, PointHand's own platform-tools,
/// ANDROID_HOME / ANDROID_SDK_ROOT, the Android Studio SDK, then PATH.
pub fn locate_adb_in(env: &dyn Env, windows: bool) -> Option<PathBuf> {
    let name = exe(windows);
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = env.var("POINTHAND_ADB") {
        candidates.push(PathBuf::from(p));
    }
    if let Some(dir) = own_platform_tools(env) {
        candidates.push(dir.join(name));
    }
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(sdk) = env.var(var) {
            candidates.push(PathBuf::from(sdk).join("platform-tools").join(name));
        }
    }
    if let Some(local) = env.var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("Android")
                .join("Sdk")
                .join("platform-tools")
                .join(name),
        );
    }
    if let Some(path) = env.var("PATH") {
        let sep = if windows { ';' } else { ':' };
        for dir in path.split(sep).filter(|d| !d.trim().is_empty()) {
            candidates.push(PathBuf::from(dir.trim_matches('"')).join(name));
        }
    }
    candidates.into_iter().find(|c| env.is_file(c))
}

/// adb on this computer, if any.
pub fn locate_adb() -> Option<PathBuf> {
    locate_adb_in(&OsEnv, cfg!(windows))
}

/// Runs the real adb executable, never through a shell, with a time limit.
pub struct ProcessAdb {
    pub path: PathBuf,
}

impl ProcessAdb {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
    /// The adb found by [`locate_adb`].
    pub fn locate() -> Result<Self> {
        locate_adb().map(Self::new).ok_or(PhoneError::AdbNotFound)
    }
}

impl AdbRunner for ProcessAdb {
    fn run(&self, args: &[String], timeout: Duration) -> Result<AdbOutput> {
        let mut cmd = Command::new(&self.path);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                PhoneError::AdbNotFound
            } else {
                PhoneError::Failed(e.to_string())
            }
        })?;
        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let out_thread = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(s) = stdout.as_mut() {
                let _ = s.read_to_end(&mut buf);
            }
            buf
        });
        let err_thread = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(s) = stderr.as_mut() {
                let _ = s.read_to_end(&mut buf);
            }
            buf
        });
        let start = std::time::Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() >= timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(PhoneError::Timeout);
                }
                Ok(None) => thread::sleep(Duration::from_millis(15)),
                Err(e) => return Err(PhoneError::Failed(e.to_string())),
            }
        };
        let stdout = out_thread.join().unwrap_or_default();
        let stderr = err_thread.join().unwrap_or_default();
        Ok(AdbOutput {
            status: status.code().unwrap_or(-1),
            stdout,
            stderr: String::from_utf8_lossy(&stderr).trim().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    struct TestEnv {
        vars: HashMap<&'static str, String>,
        files: HashSet<PathBuf>,
    }
    impl Env for TestEnv {
        fn var(&self, name: &str) -> Option<String> {
            self.vars.get(name).cloned()
        }
        fn is_file(&self, path: &Path) -> bool {
            self.files.contains(path)
        }
    }

    #[test]
    fn override_wins_then_own_copy_then_sdk_then_path() {
        let own = PathBuf::from("L")
            .join("PointHand")
            .join("platform-tools")
            .join("adb.exe");
        let sdk = PathBuf::from("S").join("platform-tools").join("adb.exe");
        let on_path = PathBuf::from("P").join("adb.exe");
        let mut env = TestEnv {
            vars: HashMap::from([
                ("LOCALAPPDATA", "L".to_string()),
                ("ANDROID_HOME", "S".to_string()),
                ("PATH", "X;P".to_string()),
            ]),
            files: HashSet::from([own.clone(), sdk.clone(), on_path.clone()]),
        };
        assert_eq!(locate_adb_in(&env, true), Some(own.clone()));
        env.files.remove(&own);
        assert_eq!(locate_adb_in(&env, true), Some(sdk.clone()));
        env.files.remove(&sdk);
        assert_eq!(locate_adb_in(&env, true), Some(on_path));
        env.vars.insert("POINTHAND_ADB", "C:/tools/adb.exe".into());
        env.files.insert(PathBuf::from("C:/tools/adb.exe"));
        assert_eq!(
            locate_adb_in(&env, true),
            Some(PathBuf::from("C:/tools/adb.exe"))
        );
    }

    #[test]
    fn nothing_found_is_none() {
        let env = TestEnv {
            vars: HashMap::from([("PATH", "/usr/bin".to_string())]),
            files: HashSet::new(),
        };
        assert_eq!(locate_adb_in(&env, false), None);
    }

    #[test]
    fn missing_binary_is_adb_not_found() {
        let adb = ProcessAdb::new(PathBuf::from("/definitely/not/here/adb"));
        assert_eq!(
            adb.run(&["version".into()], Duration::from_secs(2)),
            Err(PhoneError::AdbNotFound)
        );
    }
}
