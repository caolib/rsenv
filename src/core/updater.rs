//! 应用内更新：从 GitHub Releases 检查稳定版、下载并校验安装包，
//! 退出时通过独立的 PowerShell 进程静默运行安装器（参考 Winc 的实现）。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use std::os::windows::process::CommandExt;

const API_URL: &str = "https://api.github.com/repos/caolib/rsenv/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/caolib/rsenv/releases/latest";
/// 安装器写入应用目录的安装标记内容；没有标记视为开发运行或便携版。
pub const INSTALL_MARKER: &str = "rsenv-installation";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// 下载时读取已下载大小的间隔。
const PROGRESS_POLL: Duration = Duration::from_millis(200);
const DOWNLOAD_TIMEOUT: u64 = 1800;

/// 当前程序的版本号。
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// GitHub 上找到的新版本安装包。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    /// 安装包下载地址。
    pub url: String,
    pub size: u64,
    /// 安装包内容的 SHA-256（小写十六进制）。
    pub sha256: String,
    /// 发布页面地址（非安装版点击时打开）。
    pub page_url: String,
}

// ------------------------------------------------------------ 版本比较

fn parse_version(s: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match s.split_once('-') {
        Some((a, b)) => (a, Some(b.to_string())),
        None => (s, None),
    };
    let core = core.split('+').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch, pre))
}

/// `latest` 是否比 `current` 新（只按稳定版比较，预发布视为低于同版本稳定版）。
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(l), Some(c)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    match (l.0, l.1, l.2).cmp(&(c.0, c.1, c.2)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (&l.3, &c.3) {
            (None, None) => false,
            (None, Some(_)) => true,
            (Some(a), Some(b)) => a > b,
            (Some(_), None) => false,
        },
    }
}

// ------------------------------------------------------------ 检查更新

/// 请求 GitHub Releases 的最新稳定版；有更新时返回安装包信息。`mirror` 为用户填写的镜像前缀（可空）。
pub fn check_latest(current: &str, mirror: &str) -> Result<Option<UpdateInfo>, String> {
    let text = fetch_text(API_URL, 15, mirror)?;
    parse_release(&text, current)
}

/// 解析 GitHub Releases API 返回的 JSON。
pub fn parse_release(json: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    let root: Value = serde_json::from_str(json)
        .map_err(|e| crate::t!("core-update-parse-failed", error = e.to_string()))?;
    if root.get("draft").and_then(Value::as_bool) == Some(true)
        || root.get("prerelease").and_then(Value::as_bool) == Some(true)
    {
        return Ok(None);
    }
    let tag = root
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or_else(|| crate::t!("core-update-parse-failed", error = "tag_name"))?;
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    if parse_version(&version).is_none() {
        return Err(crate::t!("core-update-invalid-version", version = version.as_str()));
    }
    if !is_newer(&version, current) {
        return Ok(None);
    }
    let page_url = root
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    let assets = root
        .get("assets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let expected = format!("rsenv-{version}-setup-x64.exe");
    let name_of = |a: &Value| a.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let asset = assets
        .iter()
        .find(|a| name_of(a) == expected)
        .or_else(|| assets.iter().find(|a| name_of(a).ends_with("-setup-x64.exe")))
        .ok_or_else(|| crate::t!("core-update-no-asset").to_string())?;
    let url = asset
        .get("browser_download_url")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| crate::t!("core-update-parse-failed", error = "browser_download_url"))?
        .to_string();
    let size = asset
        .get("size")
        .and_then(Value::as_u64)
        .filter(|&s| s > 0)
        .ok_or_else(|| crate::t!("core-update-parse-failed", error = "size"))?;
    let digest = asset
        .get("digest")
        .and_then(Value::as_str)
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::trim)
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| crate::t!("core-update-no-digest").to_string())?
        .to_ascii_lowercase();
    Ok(Some(UpdateInfo { version, url, size, sha256: digest, page_url }))
}

/// 候选地址：填写了镜像时先走镜像，再回退 GitHub 原始地址。
pub fn candidate_urls(url: &str, mirror: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let prefix = mirror.trim().trim_end_matches('/');
    if !prefix.is_empty() {
        urls.push(format!("{prefix}/{url}"));
    }
    urls.push(url.to_string());
    urls
}

fn fetch_text(url: &str, timeout: u64, mirror: &str) -> Result<String, String> {
    let system_proxy_applied = !env_has_proxy() && !system_proxy().is_empty();
    let mut last_err = None;
    for candidate in candidate_urls(url, mirror) {
        match fetch_text_with(&candidate, timeout, true) {
            Ok(text) => return Ok(text),
            Err(e) => {
                // 系统代理不可用（如被限流）时再尝试不走代理直连。
                if system_proxy_applied {
                    if let Ok(text) = fetch_text_with(&candidate, timeout, false) {
                        return Ok(text);
                    }
                }
                last_err = Some(e);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| crate::t!("core-update-http-failed", code = "-1").to_string()))
}

fn fetch_text_with(url: &str, timeout: u64, use_proxy: bool) -> Result<String, String> {
    let timeout = timeout.to_string();
    let user_agent = format!("rsenv/{}", current_version());
    let mut cmd = if use_proxy { curl() } else { curl_direct() };
    let output = cmd
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--connect-timeout",
            "10",
            "--max-time",
            &timeout,
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            "-H",
            &format!("User-Agent: {user_agent}"),
        ])
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| crate::t!("core-update-tool-failed", error = e.to_string()))?;
    if !output.status.success() {
        return Err(curl_failure(output.status.code(), &output.stderr));
    }
    String::from_utf8(output.stdout)
        .map_err(|e| crate::t!("core-update-parse-failed", error = e.to_string()))
}

fn curl_failure(code: Option<i32>, stderr: &[u8]) -> String {
    let detail = String::from_utf8_lossy(stderr).trim().to_string();
    if detail.is_empty() {
        crate::t!("core-update-http-failed", code = code.unwrap_or(-1).to_string())
    } else {
        crate::t!("core-update-network-failed", error = detail.as_str())
    }
}

// ------------------------------------------------------------ 下载与校验

/// 下载安装包到临时目录并校验大小和 SHA-256；失败时删除临时目录。`mirror` 为用户填写的镜像前缀（可空）。
pub fn download(info: &UpdateInfo, mirror: &str, progress: &dyn Fn(u8)) -> Result<PathBuf, String> {
    let dir = update_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| crate::t!("core-update-write-failed", error = e.to_string()))?;
    let path = dir.join("rsenv-setup.exe");
    let mut last_err = None;
    let mut downloaded = false;
    for candidate in candidate_urls(&info.url, mirror) {
        let _ = std::fs::remove_file(&path);
        progress(0);
        match download_to(&candidate, &path, info.size, progress) {
            Ok(()) => {
                downloaded = true;
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let result = if downloaded {
        verify_package(&path, info)
    } else {
        Err(last_err.unwrap_or_else(|| crate::t!("core-update-http-failed", code = "-1").to_string()))
    };
    match result {
        Ok(()) => {
            progress(100);
            Ok(path)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

pub fn update_dir() -> PathBuf {
    std::env::temp_dir().join("rsenv-update")
}

fn download_to(
    url: &str,
    path: &Path,
    length: u64,
    progress: &dyn Fn(u8),
) -> Result<(), String> {
    let timeout = DOWNLOAD_TIMEOUT.to_string();
    let mut child = curl()
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--connect-timeout",
            "10",
            "--max-time",
            &timeout,
            "--output",
        ])
        .arg(path)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| crate::t!("core-update-tool-failed", error = e.to_string()))?;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                let done = std::fs::metadata(path).map_or(0, |m| m.len());
                progress(percent(done, length));
                std::thread::sleep(PROGRESS_POLL);
            }
            Err(e) => return Err(crate::t!("core-update-tool-failed", error = e.to_string())),
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|e| crate::t!("core-update-tool-failed", error = e.to_string()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(curl_failure(output.status.code(), &output.stderr))
    }
}

/// 已下载 `done` 字节、共 `length` 字节时的百分比，0 到 100；`length` 为 0 时为 0。
pub fn percent(done: u64, length: u64) -> u8 {
    if length == 0 {
        return 0;
    }
    u8::try_from(done.min(length) * 100 / length).unwrap_or(100)
}

fn verify_package(path: &Path, info: &UpdateInfo) -> Result<(), String> {
    let actual = std::fs::metadata(path)
        .map_err(|e| crate::t!("core-update-read-failed", error = e.to_string()))?
        .len();
    if actual != info.size {
        return Err(crate::t!(
            "core-update-size-mismatch",
            expected = info.size.to_string(),
            actual = actual.to_string()
        ));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| crate::t!("core-update-read-failed", error = e.to_string()))?;
    let hash = sha256_hex(&bytes);
    if !hash.eq_ignore_ascii_case(&info.sha256) {
        return Err(crate::t!("core-update-hash-mismatch").to_string());
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

// ------------------------------------------------------------ 安装标记与退出后安装

/// 当前程序是否由安装包安装（应用目录存在安装标记）。
pub fn installed_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    marker_installed(exe.parent()?).then_some(exe)
}

fn marker_installed(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(INSTALL_MARKER))
        .is_ok_and(|text| text.trim().eq_ignore_ascii_case("inno"))
}

/// 启动独立 PowerShell 进程，等本进程退出后静默运行安装包；`relaunch` 为真时安装完再启动新版。
///
/// 脚本以 `-Command` 传入，参数经环境变量传递，参数与 SHA-256 校验见 `update.ps1`。
pub fn after_exit(setup: &Path, sha256: &str, relaunch: bool) {
    let result = (|| -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(include_str!("updater/update.ps1"))
            .env("RSENV_UPDATE_PARENT", std::process::id().to_string())
            .env("RSENV_UPDATE_SETUP", setup)
            .env("RSENV_UPDATE_SHA256", sha256)
            .env("RSENV_UPDATE_EXE", &exe)
            .env("RSENV_UPDATE_RELAUNCH", if relaunch { "1" } else { "0" })
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = result {
        let dir = update_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            dir.join("install-error.log"),
            format!("rsenv: failed to start updater: {e}\n"),
        );
    }
}

// ------------------------------------------------------------ 网络与系统代理

fn curl() -> Command {
    let mut cmd = curl_direct();
    apply_system_proxy(&mut cmd);
    cmd
}

fn curl_direct() -> Command {
    let mut cmd = Command::new("curl.exe");
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// 系统代理设置（HKCU\...\Internet Settings）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SystemProxy {
    http: Option<String>,
    https: Option<String>,
    socks: Option<String>,
    bypass: Vec<String>,
}

impl SystemProxy {
    fn is_empty(&self) -> bool {
        self.http.is_none() && self.https.is_none() && self.socks.is_none()
    }
}

fn env_has_proxy() -> bool {
    ["http_proxy", "https_proxy", "all_proxy", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
}

fn system_proxy() -> SystemProxy {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
    else {
        return SystemProxy::default();
    };
    let enabled: u32 = key.get_value("ProxyEnable").unwrap_or(0);
    if enabled == 0 {
        return SystemProxy::default();
    }
    let server: String = key.get_value("ProxyServer").unwrap_or_default();
    let bypass: String = key.get_value("ProxyOverride").unwrap_or_default();
    parse_proxy_settings(&server, &bypass)
}

fn parse_proxy_settings(server: &str, bypass: &str) -> SystemProxy {
    let mut proxy = SystemProxy::default();
    let server = server.trim();
    if !server.is_empty() {
        if server.contains('=') {
            for part in server.split(';') {
                let Some((proto, host)) = part.split_once('=') else { continue };
                let host = host.trim();
                if host.is_empty() {
                    continue;
                }
                match proto.trim().to_ascii_lowercase().as_str() {
                    "http" => proxy.http = Some(host.to_string()),
                    "https" => proxy.https = Some(host.to_string()),
                    "socks" | "socks4" | "socks5" => proxy.socks = Some(host.to_string()),
                    _ => {}
                }
            }
        } else {
            proxy.http = Some(server.to_string());
            proxy.https = Some(server.to_string());
        }
    }
    proxy.bypass = bypass.split(';').filter_map(no_proxy_entry).collect();
    proxy
}

fn no_proxy_entry(raw: &str) -> Option<String> {
    let entry = raw.trim();
    if entry.is_empty() || entry.eq_ignore_ascii_case("<local>") {
        return None;
    }
    if let Some(rest) = entry.strip_prefix("*.") {
        return Some(format!(".{rest}"));
    }
    if entry.contains('*') {
        return None;
    }
    Some(entry.to_string())
}

fn proxy_url(host: &str) -> String {
    if host.contains("://") {
        host.to_string()
    } else {
        format!("http://{host}")
    }
}

fn socks_url(host: &str) -> String {
    if host.contains("://") {
        host.to_string()
    } else {
        format!("socks5h://{host}")
    }
}

fn apply_system_proxy(cmd: &mut Command) {
    if env_has_proxy() {
        return;
    }
    let proxy = system_proxy();
    if let Some(h) = proxy.http.as_deref() {
        cmd.env("http_proxy", proxy_url(h));
    }
    if let Some(h) = proxy.https.as_deref().or(proxy.http.as_deref()) {
        cmd.env("https_proxy", proxy_url(h));
    }
    if let Some(h) = proxy.socks.as_deref() {
        cmd.env("all_proxy", socks_url(h));
    }
    if !proxy.bypass.is_empty() {
        cmd.env("no_proxy", proxy.bypass.join(","));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r#"{
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/caolib/rsenv/releases/tag/v0.2.0",
        "draft": false,
        "prerelease": false,
        "assets": [{
            "name": "rsenv-0.2.0-setup-x64.exe",
            "size": 1234,
            "digest": "sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "browser_download_url": "https://github.com/caolib/rsenv/releases/download/v0.2.0/rsenv-0.2.0-setup-x64.exe"
        }]
    }"#;

    #[test]
    fn version_compare() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(is_newer("1.0.0", "1.0.0-rc1"));
        assert!(!is_newer("1.0.0-rc1", "1.0.0"));
        assert!(!is_newer("bad", "0.1.0"));
    }

    #[test]
    fn parse_release_finds_setup() {
        let info = parse_release(RELEASE, "0.1.0").unwrap().unwrap();
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.size, 1234);
        assert_eq!(info.sha256, "a".repeat(64));
        assert_eq!(info.page_url, "https://github.com/caolib/rsenv/releases/tag/v0.2.0");
        assert!(parse_release(RELEASE, "0.2.0").unwrap().is_none());
        assert!(parse_release(RELEASE, "0.3.0").unwrap().is_none());
        assert!(parse_release(&RELEASE.replace("\"draft\": false", "\"draft\": true"), "0.1.0").unwrap().is_none());
        assert!(parse_release(&RELEASE.replace("sha256:AAAA", "sha256:xyz"), "0.1.0").is_err());
        assert!(parse_release("not json", "0.1.0").is_err());
    }

    #[test]
    fn percent_math() {
        assert_eq!(percent(0, 100), 0);
        assert_eq!(percent(50, 100), 50);
        assert_eq!(percent(150, 100), 100);
        assert_eq!(percent(10, 0), 0);
    }

    #[test]
    fn mirror_candidates() {
        assert_eq!(candidate_urls("https://a/x", ""), vec!["https://a/x"]);
        assert_eq!(
            candidate_urls("https://a/x", " https://m/ "),
            vec!["https://m/https://a/x", "https://a/x"]
        );
    }

    #[test]
    fn proxy_parsing() {
        let p = parse_proxy_settings("127.0.0.1:7890", "localhost;*.local;<local>;192.168.*");
        assert_eq!(p.http.as_deref(), Some("127.0.0.1:7890"));
        assert_eq!(p.https.as_deref(), Some("127.0.0.1:7890"));
        assert_eq!(p.bypass, vec!["localhost", ".local"]);
        let p = parse_proxy_settings("http=a:1;https=b:2;socks=s:3", "");
        assert_eq!(p.http.as_deref(), Some("a:1"));
        assert_eq!(p.https.as_deref(), Some("b:2"));
        assert_eq!(p.socks.as_deref(), Some("s:3"));
    }

    #[test]
    fn verify_checks_size_and_hash() {
        let dir = std::env::temp_dir().join(format!("rsenv-verify-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("setup.exe");
        std::fs::write(&path, b"hello").unwrap();
        let hash = sha256_hex(b"hello");
        let mut info = UpdateInfo {
            version: "9.9.9".into(),
            url: String::new(),
            size: 5,
            sha256: hash.clone(),
            page_url: String::new(),
        };
        assert!(verify_package(&path, &info).is_ok());
        info.sha256 = "0".repeat(64);
        assert!(verify_package(&path, &info).is_err());
        info.sha256 = hash;
        info.size = 6;
        assert!(verify_package(&path, &info).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_marker() {
        let dir = std::env::temp_dir().join(format!("rsenv-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!marker_installed(&dir));
        std::fs::write(dir.join(INSTALL_MARKER), "inno\n").unwrap();
        assert!(marker_installed(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
