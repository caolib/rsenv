//! Windows 平台辅助：环境变更广播、Shell 打开、资源管理器定位、回收站。

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SW_SHOWNORMAL, SendMessageTimeoutW, WM_SETTINGCHANGE,
};

use crate::core::path_var::is_url;

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// 广播 `WM_SETTINGCHANGE("Environment")`，让资源管理器等程序重新加载环境变量。
pub fn broadcast_env_change() {
    let param = wide("Environment");
    let mut result = 0usize;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            param.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            5000,
            &mut result,
        );
    }
}

/// 在后台线程广播，避免阻塞 UI。
pub fn broadcast_env_change_async() {
    std::thread::spawn(broadcast_env_change);
}

fn shell_open(target: &str) -> Result<()> {
    let op = wide("open");
    let file = wide(target);
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // 返回值 > 32 表示成功
    if (r as usize) <= 32 {
        bail!("{}", crate::t!("core-open-failed-code", code = r as usize));
    }
    Ok(())
}

/// 用系统默认程序打开文件或文件夹。
pub fn open_path(path: &Path) -> Result<()> {
    if !path.exists() {
        bail!("{}", crate::t!("core-path-missing", path = path.display().to_string()));
    }
    shell_open(&path.to_string_lossy())
}

/// 仅允许 http/https。
pub fn open_url(url: &str) -> Result<()> {
    let u = url.trim();
    if !is_url(u) {
        bail!("{}", crate::t!("core-invalid-url"));
    }
    shell_open(u)
}

/// 在资源管理器中定位文件。
pub fn reveal_in_explorer(path: &Path) -> Result<()> {
    if !path.exists() {
        bail!("{}", crate::t!("core-file-missing", path = path.display().to_string()));
    }
    // Windows 路径不允许包含 `"`，直接加引号安全。
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()?;
    Ok(())
}

pub fn move_to_trash(path: &Path) -> Result<()> {
    trash::delete(path).map_err(|e| anyhow::anyhow!("{}", crate::t!("core-trash-failed", error = e.to_string())))
}
