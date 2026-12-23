//! 注册表环境变量读写（Unicode Win32 API，经 winreg）。

use std::io;

use anyhow::{Context, Result};
use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ, RegType,
};
use winreg::types::{FromRegValue, ToRegValue};
use winreg::{RegKey, RegValue};

use super::model::{EnvOp, Scope};
use super::path_var::has_env_ref;

pub const SYSTEM_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
pub const USER_KEY: &str = "Environment";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegVar {
    pub name: String,
    pub value: String,
    /// REG_EXPAND_SZ
    pub expand: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegScope {
    pub vars: Vec<RegVar>,
    /// 非字符串类型的值名（REG_DWORD/REG_MULTI_SZ 等），用于重名覆盖冲突检测。
    pub other_names: Vec<String>,
}

fn open(scope: Scope, write: bool) -> io::Result<RegKey> {
    let flags = if write { KEY_READ | KEY_SET_VALUE } else { KEY_READ };
    match scope {
        Scope::System => RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(SYSTEM_KEY, flags),
        Scope::User => {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            if write {
                hkcu.create_subkey_with_flags(USER_KEY, flags).map(|(k, _)| k)
            } else {
                hkcu.open_subkey_with_flags(USER_KEY, flags)
            }
        }
    }
}

/// 解码注册表字符串值：常规走 `FromRegValue`；若遇到孤立代理项或缺失终止符等异常字节，
/// 改用 UTF-16LE lossy 解码，避免静默清空原值。
fn decode_reg_string(raw: &RegValue) -> String {
    if let Ok(s) = String::from_reg_value(raw) {
        return s;
    }
    let units: Vec<u16> = raw
        .bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// 读取某作用域的全部字符串型变量及非字符串值名，按名称（不区分大小写）排序。
pub fn read_scope(scope: Scope) -> Result<RegScope> {
    let key = match open(scope, false) {
        Ok(k) => k,
        Err(e) if e.kind() == io::ErrorKind::NotFound && scope == Scope::User => {
            return Ok(RegScope::default());
        }
        Err(e) => {
            return Err(e).with_context(|| crate::t!("core-reg-open-failed", scope = scope.label()));
        }
    };
    let mut vars = Vec::new();
    let mut other_names = Vec::new();
    for item in key.enum_values() {
        let (name, raw) = item.with_context(|| crate::t!("core-reg-enum-failed", scope = scope.label()))?;
        let expand = match raw.vtype {
            REG_EXPAND_SZ => true,
            REG_SZ => false,
            _ => {
                other_names.push(name);
                continue;
            }
        };
        let value = decode_reg_string(&raw);
        vars.push(RegVar { name, value, expand });
    }
    vars.sort_by_key(|v| v.name.to_lowercase());
    other_names.sort_by_key(|n| n.to_lowercase());
    Ok(RegScope { vars, other_names })
}

/// 读取某作用域的全部字符串型变量，按名称（不区分大小写）排序。
pub fn read_vars(scope: Scope) -> Result<Vec<RegVar>> {
    Ok(read_scope(scope)?.vars)
}

fn existing_type(key: &RegKey, name: &str) -> Option<RegType> {
    key.get_raw_value(name).ok().map(|v| v.vtype)
}

/// 选择写入类型：
/// 1. 显式要求 `expand == Some(true)` -> `REG_EXPAND_SZ`（重命名/备份恢复保留原类型）；
/// 2. 值含合法 `%VAR%` 引用 -> `REG_EXPAND_SZ`；
/// 3. 显式要求 `expand == Some(false)` -> `REG_SZ`；
/// 4. 否则保留已有 `REG_EXPAND_SZ`，新变量用 `REG_SZ`。
fn pick_type(existing: Option<RegType>, value: &str, explicit_expand: Option<bool>) -> RegType {
    if explicit_expand == Some(true) || has_env_ref(value) {
        return REG_EXPAND_SZ;
    }
    if explicit_expand == Some(false) {
        return REG_SZ;
    }
    match existing {
        Some(REG_EXPAND_SZ) => REG_EXPAND_SZ,
        _ => REG_SZ,
    }
}

pub fn validate_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        anyhow::bail!("{}", crate::t!("core-var-name-empty"));
    }
    if name != name.trim() {
        anyhow::bail!("{}", crate::t!("core-var-name-whitespace"));
    }
    if name.contains('=') || name.contains('\0') || name.chars().any(char::is_control) {
        anyhow::bail!("{}", crate::t!("core-var-name-invalid"));
    }
    if name.chars().count() > 255 {
        anyhow::bail!("{}", crate::t!("core-var-name-too-long"));
    }
    Ok(())
}

pub fn validate_value(value: &str) -> Result<()> {
    if value.contains('\0') {
        anyhow::bail!("{}", crate::t!("core-var-value-invalid"));
    }
    Ok(())
}

/// 写入前统一校验一批操作，避免非法数据触发 UAC 或执行到一半失败。
pub fn validate_ops(ops: &[EnvOp]) -> Result<()> {
    for op in ops {
        match op {
            EnvOp::Set { name, value, .. } => {
                validate_name(name)?;
                validate_value(value)?;
            }
            EnvOp::Delete { name } => {
                if name.is_empty() || name.contains('\0') {
                    anyhow::bail!("{}", crate::t!("core-var-name-invalid"));
                }
            }
        }
    }
    Ok(())
}

fn write_op(key: &RegKey, op: &EnvOp) -> io::Result<()> {
    match op {
        EnvOp::Set { name, value, expand } => {
            let vtype = pick_type(existing_type(key, name), value, *expand);
            let mut raw = value.to_reg_value();
            raw.vtype = vtype;
            key.set_raw_value(name, &raw)
        }
        EnvOp::Delete { name } => match key.delete_value(name) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    }
}

fn rollback_ops(key: &RegKey, history: &[(String, Option<RegValue>)]) -> Option<String> {
    let mut errs = Vec::new();
    for (name, prev) in history.iter().rev() {
        let res = match prev {
            Some(raw) => key.set_raw_value(name, raw),
            None => match key.delete_value(name) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                other => other,
            },
        };
        if let Err(e) = res {
            errs.push(format!("{name}: {e}"));
        }
    }
    (!errs.is_empty()).then(|| errs.join("; "))
}

/// 在当前进程权限下直接执行一批操作。若中途失败，按逆序尝试回滚本批已写入的项。
pub fn apply_direct(scope: Scope, ops: &[EnvOp]) -> Result<()> {
    validate_ops(ops)?;
    if ops.is_empty() {
        return Ok(());
    }
    let key = open(scope, true).map_err(|e| map_io(scope, e))?;
    let mut history: Vec<(String, Option<RegValue>)> = Vec::with_capacity(ops.len());
    for op in ops {
        let name = match op {
            EnvOp::Set { name, .. } | EnvOp::Delete { name } => name.clone(),
        };
        let prev = key.get_raw_value(&name).ok();
        if let Err(e) = write_op(&key, op) {
            let primary = map_io(scope, e);
            if let Some(rb_err) = rollback_ops(&key, &history) {
                anyhow::bail!(
                    "{primary}; {}",
                    crate::t!("core-reg-rollback-failed", error = rb_err)
                );
            }
            return Err(primary);
        }
        history.push((name, prev));
    }
    Ok(())
}

fn map_io(scope: Scope, e: io::Error) -> anyhow::Error {
    if e.kind() == io::ErrorKind::PermissionDenied {
        anyhow::anyhow!("{}", crate::t!("core-reg-permission-denied", scope = scope.label()))
    } else {
        anyhow::anyhow!(
            "{}",
            crate::t!("core-reg-write-failed", scope = scope.label(), error = e.to_string())
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_rule() {
        assert_eq!(pick_type(None, "abc", None), REG_SZ);
        assert_eq!(pick_type(None, "100%", None), REG_SZ);
        assert_eq!(pick_type(None, "50% - 80%", None), REG_SZ);
        assert_eq!(pick_type(None, "%A%\\b", None), REG_EXPAND_SZ);
        assert_eq!(pick_type(Some(REG_EXPAND_SZ), "abc", None), REG_EXPAND_SZ);
        assert_eq!(pick_type(None, "abc", Some(true)), REG_EXPAND_SZ);
        assert_eq!(pick_type(Some(REG_SZ), "abc", None), REG_SZ);
    }

    #[test]
    fn name_rule() {
        assert!(validate_name("A_B").is_ok());
        assert!(validate_name(" ").is_err());
        assert!(validate_name(" A").is_err());
        assert!(validate_name("A ").is_err());
        assert!(validate_name("A=B").is_err());
        assert!(validate_name("A\nB").is_err());
        assert!(validate_value("ok").is_ok());
        assert!(validate_value("a\0b").is_err());
    }

    #[test]
    fn decode_lossy_preserves_unterminated_string() {
        // 含孤立 UTF-16 代理项时不应静默清空为空字符串
        let units: [u16; 3] = [b'A' as u16, 0xD800, 0];
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        let raw = RegValue { bytes: bytes.into(), vtype: REG_SZ };
        let decoded = decode_reg_string(&raw);
        assert!(decoded.starts_with('A'));
        assert!(!decoded.is_empty());
    }

    /// 在 HKCU\Environment 上真实读写一个临时变量。
    #[test]
    fn user_scope_round_trip() {
        let name = format!("RSENV_TEST_{}", std::process::id());
        apply_direct(Scope::User, &[EnvOp::set(&name, r"%TEMP%\x")]).unwrap();
        let vars = read_vars(Scope::User).unwrap();
        let v = vars.iter().find(|v| v.name == name).expect("written");
        assert_eq!(v.value, r"%TEMP%\x");
        assert!(v.expand);

        apply_direct(Scope::User, &[EnvOp::set(&name, "plain")]).unwrap();
        let vars = read_vars(Scope::User).unwrap();
        let v = vars.iter().find(|v| v.name == name).unwrap();
        assert!(v.expand, "保留原 REG_EXPAND_SZ 类型");

        apply_direct(Scope::User, &[EnvOp::delete(&name), EnvOp::delete(&name)]).unwrap();
        let vars = read_vars(Scope::User).unwrap();
        assert!(!vars.iter().any(|v| v.name == name));
    }

    #[test]
    fn system_scope_readable() {
        let vars = read_vars(Scope::System).unwrap();
        assert!(vars.iter().any(|v| v.name.eq_ignore_ascii_case("path")));
    }
}
