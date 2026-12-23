//! 管理员检测与 UAC 提权 helper。
//!
//! 非管理员修改系统变量时，把操作序列写入临时 JSON，用 `runas` 以管理员身份启动本程序：
//! `rsenv.exe --elevated-apply <json路径> <sha256>`。helper 校验文件哈希后执行，
//! 防止临时文件在提权前被同用户的其他进程篡改。一批操作只弹一次 UAC。

use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, TerminateProcess, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

use super::model::{EnvOp, Scope};
use super::registry;
use crate::platform::{broadcast_env_change, wide};

pub const HELPER_FLAG: &str = "--elevated-apply";
const TIMEOUT_MS: u32 = 5 * 60 * 1000;

#[derive(Debug)]
pub enum ApplyError {
    Cancelled,
    Failed(String),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApplyError::Cancelled => f.write_str(crate::t!("core-uac-cancelled")),
            ApplyError::Failed(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ApplyError {}

impl From<anyhow::Error> for ApplyError {
    fn from(e: anyhow::Error) -> Self {
        ApplyError::Failed(format!("{e:#}"))
    }
}

/// 当前进程令牌是否已提升。
pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

const TEMP_PREFIX: &str = "rsenv-elevate-";

fn temp_file() -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("{TEMP_PREFIX}{}-{nanos}-{seq}.json", std::process::id()))
}

fn err_file(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".err");
    PathBuf::from(p)
}

fn is_valid_helper_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if !name.starts_with(TEMP_PREFIX) || !name.ends_with(".json") {
        return false;
    }
    match std::fs::symlink_metadata(path) {
        Ok(m) => m.file_type().is_file(),
        Err(_) => false,
    }
}

fn write_new_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(bytes)
}

/// 以管理员身份执行系统变量操作（阻塞直到 helper 退出，应在后台线程调用）。
pub fn run_elevated(ops: &[EnvOp]) -> Result<(), ApplyError> {
    if ops.is_empty() {
        return Ok(());
    }
    registry::validate_ops(ops)?;
    let json = serde_json::to_vec(ops).map_err(|e| ApplyError::Failed(e.to_string()))?;
    let hash = sha256_hex(&json);
    let path = temp_file();
    write_new_file(&path, &json)
        .map_err(|e| ApplyError::Failed(crate::t!("core-temp-write-failed", error = e.to_string())))?;
    let result = launch_and_wait(&path, &hash);
    let err_path = err_file(&path);
    let detail = std::fs::read_to_string(&err_path).ok();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&err_path);
    match result {
        Ok(0) => Ok(()),
        Ok(code) => Err(ApplyError::Failed(match detail {
            Some(d) if !d.trim().is_empty() => crate::t!("core-elevate-failed-detail", detail = d.trim()),
            _ => crate::t!("core-elevate-failed-code", code = code),
        })),
        Err(e) => Err(e),
    }
}

fn launch_and_wait(path: &Path, hash: &str) -> Result<u32, ApplyError> {
    let exe = std::env::current_exe()
        .map_err(|e| ApplyError::Failed(crate::t!("core-exe-path-failed", error = e.to_string())))?;
    let exe_w = wide(&exe);
    let verb = wide("runas");
    let params = wide(format!("{HELPER_FLAG} \"{}\" {hash}", path.display()));
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpVerb = verb.as_ptr();
        info.lpFile = exe_w.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 {
            let code = GetLastError();
            return Err(if code == ERROR_CANCELLED {
                ApplyError::Cancelled
            } else {
                ApplyError::Failed(crate::t!("core-elevate-launch-failed", code = code))
            });
        }
        if info.hProcess.is_null() {
            return Err(ApplyError::Failed(crate::t!("core-elevate-no-handle").into()));
        }
        let wait = WaitForSingleObject(info.hProcess, TIMEOUT_MS);
        if wait != WAIT_OBJECT_0 {
            TerminateProcess(info.hProcess, 1);
            CloseHandle(info.hProcess);
            return Err(ApplyError::Failed(crate::t!("core-elevate-timeout").into()));
        }
        let mut code = 1u32;
        let got = GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        if got == 0 {
            return Err(ApplyError::Failed(crate::t!("core-elevate-no-exit-code").into()));
        }
        Ok(code)
    }
}

/// helper 入口：返回进程退出码。
pub fn helper_main(args: &[String]) -> i32 {
    let (Some(path), Some(hash)) = (args.first(), args.get(1)) else {
        return 2;
    };
    let path = PathBuf::from(path);
    if !is_valid_helper_path(&path) {
        return 2;
    }
    let fail = |code: i32, msg: String| {
        // 仅在 .err 文件尚不存在时创建，防止预置符号链接被高权限进程覆写
        let _ = write_new_file(&err_file(&path), msg.as_bytes());
        code
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => return fail(3, crate::t!("core-helper-read-failed", error = e.to_string())),
    };
    if !sha256_hex(&bytes).eq_ignore_ascii_case(hash) {
        return fail(4, crate::t!("core-helper-hash-mismatch").into());
    }
    let ops: Vec<EnvOp> = match serde_json::from_slice(&bytes) {
        Ok(o) => o,
        Err(e) => return fail(5, crate::t!("core-helper-parse-failed", error = e.to_string())),
    };
    match registry::apply_direct(Scope::System, &ops) {
        Ok(()) => {
            broadcast_env_change();
            0
        }
        Err(e) => fail(6, format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn helper_rejects_tampered_file() {
        let path = temp_file();
        std::fs::write(&path, br#"[{"op":"delete","name":"X"}]"#).unwrap();
        let code = helper_main(&[path.display().to_string(), "00".into()]);
        assert_eq!(code, 4);
        assert!(std::fs::read_to_string(err_file(&path)).unwrap().contains("校验失败"));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(err_file(&path));
    }

    #[test]
    fn helper_rejects_unexpected_path() {
        let path = std::env::temp_dir().join("other-file.json");
        std::fs::write(&path, b"[]").unwrap();
        let code = helper_main(&[path.display().to_string(), sha256_hex(b"[]")]);
        assert_eq!(code, 2);
        assert!(!err_file(&path).exists());
        let _ = std::fs::remove_file(&path);
    }
}
