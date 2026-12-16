// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Running a command: pseudo console or pipes, Job Object, timeout, stop.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::ReadFile;
use windows::Win32::System::Console::{ClosePseudoConsole, CreatePseudoConsole, COORD, HPCON};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicProcessIdList,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CreateEventW, CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, OpenProcess, ResumeThread, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
};

use crate::output::{prompt_kind, strip_ansi, Capture, PromptKind};
use crate::shells::{command_line, executable, ShellKind};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
pub const MAX_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug)]
pub struct RunSpec {
    pub shell: ShellKind,
    pub command: String,
    pub cwd: PathBuf,
    /// Clamped to MAX_TIMEOUT.
    pub timeout: Duration,
    /// Pseudo console (falls back to pipes when unavailable).
    pub pty: bool,
    /// The child's whole environment (see crate::env::sanitize).
    pub env: Vec<(String, String)>,
    pub cols: i16,
    pub rows: i16,
    /// Quiet time after which a prompt-looking last line ends the run.
    pub prompt_idle: Duration,
}

impl RunSpec {
    pub fn new(shell: ShellKind, command: impl Into<String>, cwd: impl Into<PathBuf>) -> Self {
        Self {
            shell,
            command: command.into(),
            cwd: cwd.into(),
            timeout: DEFAULT_TIMEOUT,
            pty: true,
            env: crate::env::sanitize(std::env::vars()),
            cols: 120,
            rows: 30,
            prompt_idle: Duration::from_secs(3),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum End {
    Exited,
    TimedOut,
    /// Stopped by Stop, double Escape, emergency_stop or kill().
    Stopped,
    /// Waited for input; PointHand never answers prompts itself.
    WaitingForInput {
        prompt: PromptKind,
        line: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Outcome {
    pub id: u64,
    pub exit_code: Option<i32>,
    pub end: End,
    /// Plain text for the model (ANSI stripped, capped).
    pub text: String,
    pub truncated: bool,
    pub total_bytes: usize,
    pub duration_ms: u64,
    /// True when a pseudo console was used.
    pub pty: bool,
}

struct Live {
    job: isize,
    stop: Arc<AtomicBool>,
}

fn live() -> &'static Mutex<HashMap<u64, Live>> {
    static LIVE: OnceLock<Mutex<HashMap<u64, Live>>> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(HashMap::new()))
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Stops every running command and its whole process tree. Returns how many.
pub fn kill_all() -> usize {
    let map = live().lock().unwrap();
    for l in map.values() {
        l.stop.store(true, Ordering::Release);
        // SAFETY: the job handle stays open while the entry exists.
        let _ = unsafe { TerminateJobObject(HANDLE(l.job as *mut c_void), 1) };
    }
    map.len()
}

/// Stops one command (and its tree).
pub fn kill(id: u64) -> bool {
    let map = live().lock().unwrap();
    match map.get(&id) {
        Some(l) => {
            l.stop.store(true, Ordering::Release);
            let _ = unsafe { TerminateJobObject(HANDLE(l.job as *mut c_void), 1) };
            true
        }
        None => false,
    }
}

/// Ids of the commands running now.
pub fn running() -> Vec<u64> {
    live().lock().unwrap().keys().copied().collect()
}

/// Every process id inside running commands' jobs (children included).
pub fn running_pids() -> Vec<u32> {
    let map = live().lock().unwrap();
    map.values()
        .flat_map(|l| job_pids(HANDLE(l.job as *mut c_void)))
        .collect()
}

fn job_pids(job: HANDLE) -> Vec<u32> {
    #[repr(C)]
    struct List {
        head: JOBOBJECT_BASIC_PROCESS_ID_LIST,
        more: [usize; 255],
    }
    let mut list = List {
        head: JOBOBJECT_BASIC_PROCESS_ID_LIST::default(),
        more: [0; 255],
    };
    // SAFETY: the buffer is large enough for 256 ids.
    let ok = unsafe {
        QueryInformationJobObject(
            Some(job),
            JobObjectBasicProcessIdList,
            &mut list as *mut List as *mut c_void,
            std::mem::size_of::<List>() as u32,
            None,
        )
    };
    if ok.is_err() {
        return Vec::new();
    }
    let n = (list.head.NumberOfProcessIdsInList as usize).min(256);
    let mut out = vec![list.head.ProcessIdList[0] as u32];
    out.extend(
        list.more
            .iter()
            .take(n.saturating_sub(1))
            .map(|p| *p as u32),
    );
    out.truncate(n);
    out
}

/// True while a process with this id is still running.
pub fn process_alive(pid: u32) -> bool {
    // SAFETY: plain handle query; closed below.
    unsafe {
        match OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        ) {
            Ok(h) => {
                let alive = WaitForSingleObject(h, 0) != WAIT_OBJECT_0;
                let _ = CloseHandle(h);
                alive
            }
            Err(_) => false,
        }
    }
}

/// Owns a handle and closes it once.
struct Owned(HANDLE);

impl Owned {
    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: we own the handle.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

// SAFETY: kernel handles may be used from any thread.
unsafe impl Send for Owned {}

fn pipe(inherit: bool) -> Result<(Owned, Owned), String> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: inherit.into(),
    };
    let (mut r, mut w) = (HANDLE::default(), HANDLE::default());
    // SAFETY: out-pointers to local handles.
    unsafe { CreatePipe(&mut r, &mut w, Some(&sa), 0) }.map_err(|e| format!("pipe: {e}"))?;
    Ok((Owned(r), Owned(w)))
}

fn no_inherit(h: &Owned) {
    // SAFETY: valid handle we own.
    let _ = unsafe { SetHandleInformation(h.raw(), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
}

fn new_job() -> Result<Owned, String> {
    // SAFETY: anonymous job; the info struct is fully initialised.
    unsafe {
        let job = Owned(CreateJobObjectW(None, PCWSTR::null()).map_err(|e| format!("job: {e}"))?);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        SetInformationJobObject(
            job.raw(),
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .map_err(|e| format!("job limits: {e}"))?;
        Ok(job)
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A started child: its process handle and our end of its output.
struct Child {
    process: Owned,
    output: Owned,
    /// Kept open until the child ends, then closed so the output ends.
    pty: Option<HPCON>,
    /// Our end of the pseudo console's input (unused; closed at the end).
    _input: Option<Owned>,
}

fn spawn(spec: &RunSpec, cmdline: &str, job: &Owned, want_pty: bool) -> Result<Child, String> {
    let mut cmd = wide(cmdline);
    let cwd = wide(&spec.cwd.to_string_lossy());
    let env = crate::env::block(&spec.env);
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: every pointer below refers to locals that outlive the call.
    unsafe {
        if want_pty {
            let (in_read, in_write) = pipe(false)?;
            let (out_read, out_write) = pipe(false)?;
            let hpc = CreatePseudoConsole(
                COORD {
                    X: spec.cols,
                    Y: spec.rows,
                },
                in_read.raw(),
                out_write.raw(),
                0,
            )
            .map_err(|e| format!("pseudo console: {e}"))?;
            let mut size = 0usize;
            let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size);
            let mut buf = vec![0u8; size];
            let list = LPPROC_THREAD_ATTRIBUTE_LIST(buf.as_mut_ptr() as *mut c_void);
            let started = (|| -> Result<(), String> {
                InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)
                    .map_err(|e| format!("attributes: {e}"))?;
                UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                    Some(hpc.0 as *const c_void),
                    std::mem::size_of::<HPCON>(),
                    None,
                    None,
                )
                .map_err(|e| format!("attributes: {e}"))?;
                let mut si = STARTUPINFOEXW::default();
                si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
                // Without this the child can inherit this process's
                // redirected stdio (as under a test runner or a service)
                // instead of attaching to the pseudo console.
                si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
                si.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
                si.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
                si.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
                si.lpAttributeList = list;
                CreateProcessW(
                    PCWSTR::null(),
                    Some(PWSTR(cmd.as_mut_ptr())),
                    None,
                    None,
                    false,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                    Some(env.as_ptr() as *const c_void),
                    PCWSTR(cwd.as_ptr()),
                    &si.StartupInfo,
                    &mut pi,
                )
                .map_err(|e| format!("start: {e}"))
            })();
            DeleteProcThreadAttributeList(list);
            if let Err(e) = started {
                ClosePseudoConsole(hpc);
                return Err(e);
            }
            drop(in_read);
            drop(out_write);
            let process = Owned(pi.hProcess);
            let thread = Owned(pi.hThread);
            if let Err(e) = AssignProcessToJobObject(job.raw(), process.raw()) {
                let _ = windows::Win32::System::Threading::TerminateProcess(process.raw(), 1);
                ClosePseudoConsole(hpc);
                return Err(format!("job: {e}"));
            }
            ResumeThread(thread.raw());
            Ok(Child {
                process,
                output: out_read,
                pty: Some(hpc),
                _input: Some(in_write),
            })
        } else {
            let (out_read, out_write) = pipe(true)?;
            no_inherit(&out_read);
            let (in_read, in_write) = pipe(true)?;
            no_inherit(&in_write);
            let si = STARTUPINFOW {
                cb: std::mem::size_of::<STARTUPINFOW>() as u32,
                dwFlags: STARTF_USESTDHANDLES,
                hStdInput: in_read.raw(),
                hStdOutput: out_write.raw(),
                hStdError: out_write.raw(),
                ..Default::default()
            };
            CreateProcessW(
                PCWSTR::null(),
                Some(PWSTR(cmd.as_mut_ptr())),
                None,
                None,
                true,
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                Some(env.as_ptr() as *const c_void),
                PCWSTR(cwd.as_ptr()),
                &si,
                &mut pi,
            )
            .map_err(|e| format!("start: {e}"))?;
            drop(out_write);
            drop(in_read);
            // Input is closed: a command reading it gets end-of-file.
            drop(in_write);
            let process = Owned(pi.hProcess);
            let thread = Owned(pi.hThread);
            if let Err(e) = AssignProcessToJobObject(job.raw(), process.raw()) {
                let _ = windows::Win32::System::Threading::TerminateProcess(process.raw(), 1);
                return Err(format!("job: {e}"));
            }
            ResumeThread(thread.raw());
            Ok(Child {
                process,
                output: out_read,
                pty: None,
                _input: None,
            })
        }
    }
}

fn reader(output: Owned, tx: mpsc::Sender<Vec<u8>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let mut n = 0u32;
            // SAFETY: reading into our buffer from our pipe end.
            let ok = unsafe { ReadFile(output.raw(), Some(&mut buf), Some(&mut n), None) };
            if ok.is_err() || n == 0 {
                break;
            }
            if tx.send(buf[..n as usize].to_vec()).is_err() {
                break;
            }
        }
    })
}

/// Turns bytes into text without splitting a UTF-8 character.
#[derive(Default)]
struct Utf8 {
    pending: Vec<u8>,
}

impl Utf8 {
    fn feed(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let cut = match std::str::from_utf8(&self.pending) {
            Ok(_) => self.pending.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => self.pending.len(),
        };
        let rest = self.pending.split_off(cut);
        let text = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending = rest;
        text
    }
}

/// Runs a command to the end. on_output gets the raw terminal stream (for
/// the pane); the Outcome carries the plain capped text (for the model).
pub fn run(spec: &RunSpec, on_output: impl FnMut(&str)) -> Result<Outcome, String> {
    run_observed(spec, |_| {}, on_output)
}

/// Like [run], and tells on_start the command's id (for [kill]) once it runs.
pub fn run_observed(
    spec: &RunSpec,
    on_start: impl FnOnce(u64),
    mut on_output: impl FnMut(&str),
) -> Result<Outcome, String> {
    let started = Instant::now();
    let timeout = spec.timeout.min(MAX_TIMEOUT);
    let exe = executable(spec.shell, &|k| std::env::var(k).ok(), &|p| {
        std::path::Path::new(p).exists()
    });
    let cmdline = command_line(spec.shell, &exe, &spec.command);
    let job = new_job()?;
    let (child, pty) = match spawn(spec, &cmdline, &job, spec.pty) {
        Ok(c) => (c, spec.pty),
        Err(_) if spec.pty => (spawn(spec, &cmdline, &job, false)?, false),
        Err(e) => return Err(e),
    };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    live().lock().unwrap().insert(
        id,
        Live {
            job: job.raw().0 as isize,
            stop: stop.clone(),
        },
    );
    on_start(id);

    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let Child {
        process,
        output,
        pty: hpc,
        _input,
    } = child;
    let read = reader(output, tx);
    let mut utf8 = Utf8::default();
    let mut capture = Capture::default();
    let mut raw_tail = String::new();
    let mut last_output = Instant::now();
    let mut end = None;
    let mut handle_chunk = |chunk: &[u8], raw_tail: &mut String| {
        let text = utf8.feed(chunk);
        if !text.is_empty() {
            on_output(&text);
            raw_tail.push_str(&text);
            if raw_tail.len() > 4096 {
                let cut = raw_tail.len() - 4096;
                let cut = (cut..raw_tail.len())
                    .find(|i| raw_tail.is_char_boundary(*i))
                    .unwrap_or(0);
                raw_tail.drain(..cut);
            }
        }
        text
    };
    let mut plain_pending = String::new();
    loop {
        while let Ok(chunk) = rx.try_recv() {
            let text = handle_chunk(&chunk, &mut raw_tail);
            if !text.is_empty() {
                last_output = Instant::now();
                plain_pending.push_str(&text);
            }
        }
        if !plain_pending.is_empty() {
            // Strip on line boundaries so escape sequences are not cut.
            if let Some(i) = plain_pending.rfind('\n') {
                let done: String = plain_pending.drain(..=i).collect();
                capture.push(&strip_ansi(&done));
            }
        }
        // SAFETY: waiting on our own process handle.
        if unsafe { WaitForSingleObject(process.raw(), 50) } == WAIT_OBJECT_0 {
            // A kill ends the process before this loop sees the flag.
            if stop.load(Ordering::Acquire) {
                end = Some(End::Stopped);
            }
            break;
        }
        if stop.load(Ordering::Acquire) {
            end = Some(End::Stopped);
            break;
        }
        if started.elapsed() >= timeout {
            end = Some(End::TimedOut);
            break;
        }
        if last_output.elapsed() >= spec.prompt_idle {
            let line = strip_ansi(&raw_tail)
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .to_string();
            let line = if line.is_empty() {
                capture.last_line()
            } else {
                line
            };
            if let Some(prompt) = prompt_kind(&line) {
                end = Some(End::WaitingForInput {
                    prompt,
                    line: line.trim().to_string(),
                });
                break;
            }
        }
    }
    if end.is_some() {
        // SAFETY: our job handle.
        let _ = unsafe { TerminateJobObject(job.raw(), 1) };
        // SAFETY: wait for the process to go.
        unsafe { WaitForSingleObject(process.raw(), 5000) };
    }
    let mut code = 0u32;
    // SAFETY: our process handle.
    let exit_code = unsafe { GetExitCodeProcess(process.raw(), &mut code) }
        .ok()
        .map(|_| code as i32);
    if let Some(h) = hpc {
        // Ends the output stream once the child is gone.
        // SAFETY: the pseudo console we created; the reader drains output.
        unsafe { ClosePseudoConsole(h) };
    }
    // Commands that exited normally: collect what is still in the pipe.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(chunk) => {
                let text = handle_chunk(&chunk, &mut raw_tail);
                plain_pending.push_str(&text);
            }
            Err(mpsc::RecvTimeoutError::Timeout) if read.is_finished() => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    if !plain_pending.is_empty() {
        capture.push(&strip_ansi(&plain_pending));
    }
    live().lock().unwrap().remove(&id);
    // Closing the job ends anything the command left behind.
    drop(job);
    drop(_input);
    Ok(Outcome {
        id,
        exit_code: if end.is_some() { None } else { exit_code },
        end: end.unwrap_or(End::Exited),
        text: capture.text().trim_end().to_string(),
        truncated: capture.truncated(),
        total_bytes: capture.total_bytes(),
        duration_ms: started.elapsed().as_millis() as u64,
        pty,
    })
}

/// Stops every command whenever any PointHand process broadcasts a stop
/// (Stop button, double Escape, MCP emergency_stop). Runs forever; start it
/// on its own thread.
pub fn watch_shared_stop() {
    let name = wide(crate::SHARED_STOP_EVENT);
    // SAFETY: named event in the session namespace.
    let Ok(event) = (unsafe { CreateEventW(None, true, false, PCWSTR(name.as_ptr())) }) else {
        return;
    };
    let event = Owned(event);
    loop {
        // SAFETY: waiting on our handle.
        if unsafe { WaitForSingleObject(event.raw(), INFINITE) } != WAIT_OBJECT_0 {
            return;
        }
        kill_all();
        while unsafe { WaitForSingleObject(event.raw(), 0) } == WAIT_OBJECT_0 {
            kill_all();
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::PromptKind;

    /// kill_all reaches every command, so runner tests take turns.
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        static M: Mutex<()> = Mutex::new(());
        M.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn spec(shell: ShellKind, cmd: &str, pty: bool) -> RunSpec {
        RunSpec {
            pty,
            ..RunSpec::new(shell, cmd, std::env::temp_dir())
        }
    }

    #[test]
    fn cmd_runs_through_pipes_and_pty() {
        let _s = serial();
        for pty in [false, true] {
            let mut streamed = String::new();
            let o = run(&spec(ShellKind::Cmd, "echo hello-pointhand", pty), |t| {
                streamed.push_str(t)
            })
            .unwrap();
            assert_eq!(o.end, End::Exited, "{o:?}");
            assert_eq!(o.exit_code, Some(0));
            assert!(o.text.contains("hello-pointhand"), "pty={pty}: {o:?}");
            assert!(streamed.contains("hello-pointhand"));
            assert_eq!(
                o.pty, pty,
                "pseudo console should be available on Windows 10+"
            );
            assert!(running().is_empty());
        }
    }

    #[test]
    fn exit_codes_and_powershell() {
        let _s = serial();
        let o = run(&spec(ShellKind::Cmd, "exit 3", false), |_| {}).unwrap();
        assert_eq!(o.exit_code, Some(3));
        let o = run(
            &spec(
                ShellKind::PowerShell,
                "Write-Output (40 + 2); 'şifre-yok ünlü'",
                false,
            ),
            |_| {},
        )
        .unwrap();
        assert!(o.text.contains("42"), "{o:?}");
        assert!(o.text.contains("şifre-yok ünlü"), "UTF-8: {o:?}");
        let o = run(
            &spec(ShellKind::PowerShell, "Write-Output 'tty-ok'", true),
            |_| {},
        )
        .unwrap();
        assert!(o.text.contains("tty-ok"), "{o:?}");
    }

    #[test]
    fn timeout_stops_the_command() {
        let _s = serial();
        let mut s = spec(ShellKind::Cmd, "ping -n 30 127.0.0.1", false);
        s.timeout = Duration::from_secs(1);
        let t = Instant::now();
        let o = run(&s, |_| {}).unwrap();
        assert_eq!(o.end, End::TimedOut);
        assert!(t.elapsed() < Duration::from_secs(10));
        assert_eq!(o.exit_code, None);
    }

    #[test]
    fn kill_all_ends_the_whole_tree() {
        let _s = serial();
        let s = spec(
            ShellKind::Cmd,
            "start /b ping -n 60 127.0.0.1 >nul & ping -n 60 127.0.0.1 >nul",
            false,
        );
        let h = std::thread::spawn(move || run(&s, |_| {}).unwrap());
        let mut pids = Vec::new();
        for _ in 0..100 {
            pids = running_pids();
            if pids.len() >= 3 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(pids.len() >= 3, "cmd and two pings: {pids:?}");
        assert!(kill_all() >= 1);
        let o = h.join().unwrap();
        assert_eq!(o.end, End::Stopped);
        std::thread::sleep(Duration::from_millis(300));
        for p in pids {
            assert!(!process_alive(p), "process {p} survived");
        }
    }

    #[test]
    fn leftover_background_processes_end_with_the_command() {
        let _s = serial();
        let s = spec(
            ShellKind::Cmd,
            "start /b ping -n 60 127.0.0.1 >nul & echo started",
            false,
        );
        let h = std::thread::spawn(move || {
            let mut pids = Vec::new();
            let o = run(&s, |_| pids = running_pids()).unwrap();
            (o, pids)
        });
        let (o, pids) = h.join().unwrap();
        assert_eq!(o.end, End::Exited);
        std::thread::sleep(Duration::from_millis(300));
        for p in pids {
            assert!(!process_alive(p), "process {p} outlived its command");
        }
    }

    #[test]
    fn secrets_do_not_reach_the_child() {
        let _s = serial();
        let mut vars: Vec<(String, String)> = std::env::vars().collect();
        vars.push(("POINTHAND_TEST_TOKEN".into(), "do-not-pass".into()));
        vars.push(("MY_API_KEY".into(), "do-not-pass".into()));
        vars.push(("POINTHAND_HARMLESS_LOOKING".into(), "x".into()));
        let mut s = spec(ShellKind::Cmd, "set", false);
        s.env = crate::env::sanitize(vars);
        let o = run(&s, |_| {}).unwrap();
        assert!(!o.text.contains("do-not-pass"), "{}", o.text);
        assert!(!o.text.to_uppercase().contains("POINTHAND_"));
        assert!(o.text.to_uppercase().contains("PATH="));
    }

    #[test]
    fn runs_in_the_working_folder() {
        let _s = serial();
        let dir = std::env::temp_dir().join(format!("ph-cwd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let o = run(
            &RunSpec {
                pty: false,
                ..RunSpec::new(ShellKind::Cmd, "cd", &dir)
            },
            |_| {},
        )
        .unwrap();
        assert!(
            o.text
                .to_lowercase()
                .contains(&dir.file_name().unwrap().to_string_lossy().to_lowercase()),
            "{o:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_password_prompt_is_never_answered() {
        let _s = serial();
        let mut s = spec(ShellKind::Cmd, "set /p x=Password: ", true);
        s.prompt_idle = Duration::from_millis(1500);
        s.timeout = Duration::from_secs(30);
        let o = run(&s, |_| {}).unwrap();
        match &o.end {
            End::WaitingForInput { prompt, .. } => assert_eq!(*prompt, PromptKind::Password),
            other => panic!("{other:?} {o:?}"),
        }
    }

    #[test]
    fn closed_input_does_not_hang_in_pipe_mode() {
        let _s = serial();
        let mut s = spec(ShellKind::Cmd, "set /p x=Name? & echo after", false);
        s.timeout = Duration::from_secs(20);
        let o = run(&s, |_| {}).unwrap();
        assert_eq!(o.end, End::Exited, "{o:?}");
        assert!(o.text.contains("after"));
    }

    #[test]
    fn long_output_is_capped_for_the_model() {
        let _s = serial();
        let o = run(
            &spec(
                ShellKind::Cmd,
                "for /l %i in (1,1,12000) do @echo line-%i",
                false,
            ),
            |_| {},
        )
        .unwrap();
        assert!(o.truncated, "{} bytes", o.total_bytes);
        assert!(o.text.contains("line-1\n") || o.text.contains("line-1\r"));
        assert!(o.text.contains("line-12000"));
        assert!(o.text.contains("bytes left out"));
        assert!(o.text.len() < 90 * 1024);
    }

    #[test]
    fn a_shared_stop_ends_running_commands() {
        let _s = serial();
        std::thread::spawn(watch_shared_stop);
        std::thread::sleep(Duration::from_millis(200));
        let s = spec(ShellKind::Cmd, "ping -n 60 127.0.0.1", false);
        let h = std::thread::spawn(move || run(&s, |_| {}).unwrap());
        for _ in 0..50 {
            if !running().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let name = wide(crate::SHARED_STOP_EVENT);
        unsafe {
            let e = CreateEventW(None, true, false, PCWSTR(name.as_ptr())).unwrap();
            let _ = windows::Win32::System::Threading::SetEvent(e);
            std::thread::sleep(Duration::from_millis(300));
            let _ = windows::Win32::System::Threading::ResetEvent(e);
            let _ = CloseHandle(e);
        }
        let o = h.join().unwrap();
        assert_eq!(o.end, End::Stopped);
    }

    #[test]
    fn utf8_chunks_are_joined() {
        let mut u = Utf8::default();
        let bytes = "ş".as_bytes();
        assert_eq!(u.feed(&bytes[..1]), "");
        assert_eq!(u.feed(&bytes[1..]), "ş");
    }
}
