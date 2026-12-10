//! Runs a program with the signed-in user's ordinary rights and reads what it prints.
//!
//! This app runs as administrator, and a program it starts normally would too. That is unsafe for anything living in a
//! folder the user can write to (Claude Code does): any program on the PC could swap the file and be handed
//! administrator rights. So when this app is elevated, the child gets the desktop's (Explorer's) token instead. If that
//! token can't be had, nothing is started.
use std::ffi::{c_void, OsStr};
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::time::{Duration, Instant};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0};
use windows::Win32::Security::{
    DuplicateTokenEx, SecurityImpersonation, TokenPrimary, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_QUERY,
};
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, SW_HIDE};

/// Far more than anything we run prints; a runaway child stops being read here.
const MAX_OUTPUT: usize = 1 << 20;

/// Runs `exe` without a window, in `dir`, never with administrator rights, and returns its standard output.
pub fn output(exe: &Path, args: &[&OsStr], dir: &Path, timeout: Duration) -> Result<String, String> {
    let elevated = unsafe { IsUserAnAdmin().as_bool() };
    run(exe, args, dir, timeout, elevated)
}

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Appends `arg` to a command line, quoted the way Windows programs split it apart again.
fn push_arg(line: &mut Vec<u16>, arg: &OsStr) {
    const QUOTE: u16 = b'"' as u16;
    const SLASH: u16 = b'\\' as u16;
    if !line.is_empty() {
        line.push(b' ' as u16);
    }
    let units: Vec<u16> = arg.encode_wide().collect();
    if !units.is_empty() && !units.iter().any(|&c| c == QUOTE || c == b' ' as u16 || c == b'\t' as u16) {
        line.extend(units);
        return;
    }
    line.push(QUOTE);
    let mut slashes = 0;
    for c in units {
        if c == SLASH {
            slashes += 1;
        } else {
            // Backslashes are literal except in front of a quote, where each one must be doubled.
            if c == QUOTE {
                line.extend(std::iter::repeat_n(SLASH, slashes + 1));
            }
            slashes = 0;
        }
        line.push(c);
    }
    line.extend(std::iter::repeat_n(SLASH, slashes));
    line.push(QUOTE);
}

/// This process's environment in the form CreateProcess takes it.
fn environment() -> Vec<u16> {
    let mut block = Vec::new();
    for (key, value) in std::env::vars_os() {
        block.extend(key.encode_wide());
        block.push(b'=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// A copy of the desktop's token: the signed-in user without administrator rights.
fn desktop_token() -> Result<Owned, String> {
    unsafe {
        let shell = GetShellWindow();
        let mut pid = 0u32;
        if shell.is_invalid() || GetWindowThreadProcessId(shell, Some(&mut pid)) == 0 {
            return Err("the Windows shell isn't running".into());
        }
        let process = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|e| e.to_string())?);
        let mut token = HANDLE::default();
        OpenProcessToken(process.0, TOKEN_DUPLICATE, &mut token).map_err(|e| e.to_string())?;
        let token = Owned(token);
        let mut copy = HANDLE::default();
        let access = TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID;
        DuplicateTokenEx(token.0, access, None, SecurityImpersonation, TokenPrimary, &mut copy).map_err(|e| e.to_string())?;
        Ok(Owned(copy))
    }
}

/// `lower`: start the child with the desktop's token instead of our own.
fn run(exe: &Path, args: &[&OsStr], dir: &Path, timeout: Duration, lower: bool) -> Result<String, String> {
    let (mut reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let nul = std::fs::File::options().read(true).write(true).open("NUL").map_err(|e| e.to_string())?;
    let (out, nul_h) = (HANDLE(writer.as_raw_handle()), HANDLE(nul.as_raw_handle()));
    for h in [out, nul_h] {
        unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }.map_err(|e| e.to_string())?;
    }

    let app = wide(exe.as_os_str());
    let mut line = Vec::new();
    push_arg(&mut line, exe.as_os_str());
    for a in args {
        push_arg(&mut line, a);
    }
    line.push(0);
    let cwd = wide(dir.as_os_str());
    let env = environment();
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW,
        wShowWindow: SW_HIDE.0 as u16,
        hStdInput: nul_h,
        hStdOutput: out,
        hStdError: nul_h,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    let flags = CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT;
    let env_p = Some(env.as_ptr() as *const c_void);
    unsafe {
        if lower {
            let token = desktop_token()?;
            CreateProcessWithTokenW(token.0, CREATE_PROCESS_LOGON_FLAGS(0), PCWSTR(app.as_ptr()), Some(PWSTR(line.as_mut_ptr())), flags, env_p, PCWSTR(cwd.as_ptr()), &si, &mut pi)
        } else {
            CreateProcessW(PCWSTR(app.as_ptr()), Some(PWSTR(line.as_mut_ptr())), None, None, true, flags, env_p, PCWSTR(cwd.as_ptr()), &si, &mut pi)
        }
    }
    .map_err(|e| e.to_string())?;
    let (process, _thread) = (Owned(pi.hProcess), Owned(pi.hThread));
    drop(writer);
    drop(nul);

    // Only what is already in the pipe is read, so a leftover grandchild that keeps it open can't stall us.
    let mut text = Vec::new();
    let mut drain = |text: &mut Vec<u8>| loop {
        let mut waiting = 0u32;
        let peek = unsafe { PeekNamedPipe(HANDLE(reader.as_raw_handle()), None, 0, None, Some(&mut waiting), None) };
        if peek.is_err() || waiting == 0 || text.len() >= MAX_OUTPUT {
            return;
        }
        let mut buf = [0u8; 4096];
        match reader.read(&mut buf[..(waiting as usize).min(4096)]) {
            Ok(n) if n > 0 => text.extend_from_slice(&buf[..n]),
            _ => return,
        }
    };
    let start = Instant::now();
    loop {
        drain(&mut text);
        if unsafe { WaitForSingleObject(process.0, 50) } == WAIT_OBJECT_0 {
            drain(&mut text);
            return Ok(String::from_utf8_lossy(&text).into_owned());
        }
        if start.elapsed() > timeout {
            unsafe {
                let _ = TerminateProcess(process.0, 1);
            }
            return Err("timed out".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd() -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var_os("ComSpec").unwrap())
    }

    fn quoted(a: &str) -> String {
        let mut line = Vec::new();
        push_arg(&mut line, OsStr::new(a));
        String::from_utf16(&line).unwrap()
    }

    #[test]
    fn arguments_are_quoted_only_when_needed() {
        assert_eq!(quoted("/usage"), "/usage");
        assert_eq!(quoted(""), "\"\"");
        assert_eq!(quoted("a b"), "\"a b\"");
        assert_eq!(quoted("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quoted("C:\\a folder\\"), "\"C:\\a folder\\\\\"");
    }

    #[test]
    fn reads_what_the_program_prints() {
        let args = [OsStr::new("/c"), OsStr::new("echo"), OsStr::new("hello")];
        let out = run(&cmd(), &args, &std::env::temp_dir(), Duration::from_secs(10), false).unwrap();
        assert_eq!(out.trim(), "hello");
    }

    #[test]
    fn a_leftover_child_holding_the_output_open_does_not_stall() {
        let args = ["/c", "start", "/b", "ping", "-n", "8", "127.0.0.1"].map(OsStr::new);
        let start = Instant::now();
        run(&cmd(), &args, &std::env::temp_dir(), Duration::from_secs(10), false).unwrap();
        assert!(start.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let args = ["/c", "ping", "-n", "8", "127.0.0.1"].map(OsStr::new);
        assert_eq!(run(&cmd(), &args, &std::env::temp_dir(), Duration::from_millis(500), false), Err("timed out".to_string()));
    }
}
