//! Path 类（分号分隔的路径列表）变量的识别、拆分与路径检测。
//!
//! 旧插件在主页、diff、增量导入中使用了不同的 Path 判定口径，这里统一为
//! [`is_path_list_var`] 一处规则。

use std::path::Path;

fn has_bad_path_chars(s: &str) -> bool {
    s.contains('=')
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | '|' | '*' | '?'))
}

fn is_drive_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn is_unc_path(s: &str) -> bool {
    let Some(rest) = s.strip_prefix(r"\\") else {
        return false;
    };
    match rest.find('\\') {
        Some(i) => i > 0 && i + 1 < rest.len(),
        None => false,
    }
}

fn is_env_ref_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '(' | ')')
}

/// 是否包含合法的 `%VAR%` 环境变量引用（排除单 `%`、含空格或标点的伪匹配）。
pub fn has_env_ref(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let Some(rel) = s[i + 1..].find('%') {
                let name = &s[i + 1..i + 1 + rel];
                if !name.is_empty() && name.chars().all(is_env_ref_name_char) {
                    return true;
                }
                i += 1 + rel;
                continue;
            }
            break;
        }
        i += 1;
    }
    false
}

/// 是否看起来像文件系统路径（盘符、UNC、含斜杠、含 `%VAR%`）。
/// 排除含 `=`（连接串/命令行键值）及非法路径字符的文本。
pub fn is_path_like(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    let s = t.strip_prefix("file:").unwrap_or(t).trim_matches('"');
    if s.is_empty() || has_bad_path_chars(s) {
        return false;
    }
    is_drive_path(s)
        || is_unc_path(s)
        || s.contains('\\')
        || s.starts_with('/')
        || s.starts_with("./")
        || s.starts_with("../")
        || s.starts_with("~/")
        || has_env_ref(s)
}

/// 展开后的文本是否为可安全用于文件系统存在性检测的 Windows 绝对路径。
/// 排除相对路径、POSIX 风格路径、未展开的 `%VAR%`、连接串及非法字符。
pub fn is_checkable_windows_path(expanded: &str) -> bool {
    let s = expanded.trim().trim_matches('"');
    if s.is_empty() || has_bad_path_chars(s) || has_env_ref(s) {
        return false;
    }
    is_drive_path(s) || is_unc_path(s)
}

/// 按 `;` 拆分，去空白，去空项。
pub fn split_path_value(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

pub fn is_path_var_name(name: &str) -> bool {
    name.trim().to_lowercase().contains("path")
}

/// 名字含 path 但不是路径列表的已知变量（如 PATHEXT 是扩展名列表）。
fn is_non_path_list_name(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case("pathext")
}

/// 统一规则：值含 `;` 且拆分后多于一项，并且任一项像路径，
/// 或者变量名含 `path`（但排除 PATHEXT 这类非路径列表）。
pub fn is_path_list_var(name: &str, value: &str) -> bool {
    let v = value.trim();
    if !v.contains(';') {
        return false;
    }
    let segs = split_path_value(v);
    segs.len() > 1
        && (segs.iter().any(|s| is_path_like(s))
            || (is_path_var_name(name) && !is_non_path_list_name(name)))
}

/// 用 lookup 展开 `%VAR%`；找不到的保留原样。
pub fn expand_with(s: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match lookup(name) {
                    Some(v) => out.push_str(&v),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            Some(_) => {
                // `%%`：原样保留第一个 `%`，第二个参与后续匹配
                out.push('%');
                rest = after;
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// 清理 `file:` 前缀与首尾引号/空白，得到可检测的路径文本。
pub fn clean_path(s: &str) -> &str {
    let t = s.trim();
    let t = t.strip_prefix("file:").unwrap_or(t);
    t.trim_matches('"')
}

/// 判重用的规范化键（输入应为已展开变量的路径）：清理引号/file: 前缀，统一斜杠，
/// 合并重复分隔符，去掉末尾斜杠（保留盘符根如 `C:\` 与 UNC 前缀），忽略大小写。
pub fn dedupe_key(expanded: &str) -> String {
    let s = clean_path(expanded).replace('/', "\\");
    let unc = s.starts_with("\\\\");
    let (prefix, rest) = if unc { ("\\\\", &s[2..]) } else { ("", s.as_str()) };
    let mut out = String::with_capacity(s.len());
    out.push_str(prefix);
    let mut prev_sep = false;
    for c in rest.chars() {
        if c == '\\' {
            if !prev_sep {
                out.push(c);
            }
            prev_sep = true;
        } else {
            out.push(c);
            prev_sep = false;
        }
    }
    let drive_root = out.len() == 3 && out.as_bytes()[1] == b':' && out.ends_with('\\');
    let min_len = if unc { 2 } else { 1 };
    while out.len() > min_len && out.ends_with('\\') && !drive_root {
        out.pop();
    }
    out.to_lowercase()
}

/// 路径状态：不存在 / 文件 / 目录。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    Missing,
    File,
    Dir,
}

pub fn path_kind(expanded: &str) -> PathKind {
    let p = Path::new(expanded);
    match std::fs::metadata(p) {
        Ok(m) if m.is_dir() => PathKind::Dir,
        Ok(_) => PathKind::File,
        Err(_) => PathKind::Missing,
    }
}

/// 不区分大小写去重（保留首次出现的顺序）。
pub fn dedupe_paths(items: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    items
        .iter()
        .filter(|s| {
            let k = s.trim().to_lowercase();
            k.is_empty() || seen.insert(k)
        })
        .cloned()
        .collect()
}

/// 合并路径列表：保留 base 顺序，追加 extra 中不重复的项。
pub fn merge_paths(base: &[String], extra: &[String]) -> Vec<String> {
    let mut seen: std::collections::HashSet<String> = base.iter().map(|s| s.trim().to_lowercase()).collect();
    let mut out = base.to_vec();
    for e in extra {
        if seen.insert(e.trim().to_lowercase()) {
            out.push(e.clone());
        }
    }
    out
}

/// 仅允许 http/https URL。
pub fn is_url(s: &str) -> bool {
    let t = s.trim();
    let lower = t.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !t.contains(char::is_whitespace) && !t.contains(';')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_like() {
        assert!(is_path_like(r"C:\Windows"));
        assert!(is_path_like("D:/tools"));
        assert!(is_path_like(r"\\server\share"));
        assert!(is_path_like("%JAVA_HOME%"));
        assert!(is_path_like("/usr/bin"));
        assert!(is_path_like("./bin"));
        assert!(is_path_like(r"bin\tool"));
        assert!(!is_path_like("https://example.com"));
        assert!(!is_path_like("group/small"));
        assert!(!is_path_like("hello"));
        assert!(!is_path_like("100%"));
        assert!(!is_path_like("50% - 80%"));
        assert!(!is_path_like(r"Server=host\inst"));
    }

    #[test]
    fn checkable_windows_path() {
        assert!(is_checkable_windows_path(r"C:\Windows\System32"));
        assert!(is_checkable_windows_path("D:/tools"));
        assert!(is_checkable_windows_path(r"\\server\share"));
        assert!(!is_checkable_windows_path("./bin"));
        assert!(!is_checkable_windows_path("../bin"));
        assert!(!is_checkable_windows_path("~/.config"));
        assert!(!is_checkable_windows_path("/usr/bin"));
        assert!(!is_checkable_windows_path(r"DOMAIN\user"));
        assert!(!is_checkable_windows_path(r"%UNKNOWN_VAR%\bin"));
        assert!(!is_checkable_windows_path(r"Server=C:\a"));
    }

    #[test]
    fn path_list_rule() {
        assert!(is_path_list_var("Path", r"C:\a;C:\b"));
        assert!(is_path_list_var("PSModulePath", r"C:\a;C:\b"));
        assert!(is_path_list_var("FOO", r"C:\a;x"));
        assert!(is_path_list_var("CLASSPATH", ".;lib"));
        assert!(!is_path_list_var("PATHEXT", ".COM;.EXE;.BAT"));
        assert!(!is_path_list_var("Path", r"C:\a"));
        assert!(!is_path_list_var("Path", r"C:\a;"));
        assert!(!is_path_list_var("FOO", "a;b"));
        assert!(!is_path_list_var("DB_CONN", r"Server=host\inst;Database=app;Uid=sa"));
    }

    #[test]
    fn expand() {
        let f = |n: &str| (n.eq_ignore_ascii_case("home")).then(|| "C:\\Users\\me".to_string());
        assert_eq!(expand_with(r"%HOME%\bin", f), r"C:\Users\me\bin");
        assert_eq!(expand_with(r"%NOPE%\bin", f), r"%NOPE%\bin");
        assert_eq!(expand_with("100%", f), "100%");
        assert_eq!(expand_with("a%%b", f), "a%%b", "与 ExpandEnvironmentStrings 一致，原样保留");
    }

    #[test]
    fn dedupe_key_normalizes() {
        assert_eq!(dedupe_key(r"C:\Program Files\"), dedupe_key("c:/program files"));
        assert_eq!(dedupe_key(r#""C:\Tools""#), dedupe_key(r"file:C:\tools"));
        assert_eq!(dedupe_key(r"C:\\a\\\b"), dedupe_key(r"C:\a\b"));
        assert_ne!(dedupe_key(r"C:\"), dedupe_key("C:"));
        assert_eq!(dedupe_key(r"C:\"), "c:\\");
        assert_eq!(dedupe_key(r"\\server\share\"), r"\\server\share");
        assert_ne!(dedupe_key(r"\\server\share"), dedupe_key(r"\server\share"));
    }

    #[test]
    fn dedupe_and_merge() {
        let v: Vec<String> = [r"C:\a", r"c:\A", r"C:\b"].iter().map(|s| s.to_string()).collect();
        assert_eq!(dedupe_paths(&v), vec![r"C:\a".to_string(), r"C:\b".to_string()]);
        let extra: Vec<String> = [r"C:\B", r"C:\c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(merge_paths(&v[..1], &extra), vec![r"C:\a", r"C:\B", r"C:\c"]);
    }

    #[test]
    fn url() {
        assert!(is_url("https://example.com/x"));
        assert!(is_url("http://localhost:8080"));
        assert!(!is_url("ftp://x"));
        assert!(!is_url("https://"));
        assert!(!is_url("https://a b"));
    }
}
