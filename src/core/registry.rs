//! 注册表环境变量读写（Unicode Win32 API，经 winreg）。

use std::io;

use anyhow::{Context, Result};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ, RegType};
use winreg::types::{FromRegValue, ToRegValue};

use super::model::{EnvOp, Scope};

pub const SYSTEM_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
pub const USER_KEY: &str = "Environment";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegVar {
    pub name: String,
    pub value: String,
    /// REG_EXPAND_SZ
    pub expand: bool,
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

/// 读取某作用域的全部字符串型变量，按名称（不区分大小写）排序。
pub fn read_vars(scope: Scope) -> Result<Vec<RegVar>> {
    let key = match open(scope, false) {
        Ok(k) => k,
        Err(e) if e.kind() == io::ErrorKind::NotFound && scope == Scope::User => return Ok(Vec::new()),
        Err(e) => {
            return Err(e).with_context(|| crate::t!("core-reg-open-failed", scope = scope.label()));
        }
    };
    let mut out = Vec::new();
    for item in key.enum_values() {
        let (name, raw) = item.with_context(|| crate::t!("core-reg-enum-failed", scope = scope.label()))?;
        let expand = match raw.vtype {
            REG_EXPAND_SZ => true,
            REG_SZ => false,
            _ => continue,
        };
        let value = String::from_reg_value(&raw).unwrap_or_default();
        out.push(RegVar { name, value, expand });
    }
    out.sort_by_key(|v| v.name.to_lowercase());
    Ok(out)
}

fn existing_type(key: &RegKey, name: &str) -> Option<RegType> {
    key.get_raw_value(name).ok().map(|v| v.vtype)
}

/// 选择写入类型：值含 `%` 用 REG_EXPAND_SZ；否则保留原类型，新变量用 REG_SZ。
fn pick_type(existing: Option<RegType>, value: &str) -> RegType {
    if value.contains('%') {
        return REG_EXPAND_SZ;
    }
    match existing {
        Some(REG_EXPAND_SZ) => REG_EXPAND_SZ,
        _ => REG_SZ,
    }
}

pub fn validate_name(name: &str) -> Result<()> {
    let n = name.trim();
    if n.is_empty() {
        anyhow::bail!("{}", crate::t!("core-var-name-empty"));
    }
    if n.contains('=') || n.contains('\0') {
        anyhow::bail!("{}", crate::t!("core-var-name-invalid"));
    }
    if n.chars().count() > 255 {
        anyhow::bail!("{}", crate::t!("core-var-name-too-long"));
    }
    Ok(())
}

fn write_op(key: &RegKey, op: &EnvOp) -> io::Result<()> {
    match op {
        EnvOp::Set { name, value } => {
            let vtype = pick_type(existing_type(key, name), value);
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

/// 在当前进程权限下直接执行一批操作。遇到错误立即返回（之前的操作已生效）。
pub fn apply_direct(scope: Scope, ops: &[EnvOp]) -> Result<()> {
    for op in ops {
        if let EnvOp::Set { name, .. } = op {
            validate_name(name)?;
        }
    }
    let key = open(scope, true).map_err(|e| map_io(scope, e))?;
    for op in ops {
        write_op(&key, op).map_err(|e| map_io(scope, e))?;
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
        assert_eq!(pick_type(None, "abc"), REG_SZ);
        assert_eq!(pick_type(None, "%A%\\b"), REG_EXPAND_SZ);
        assert_eq!(pick_type(Some(REG_EXPAND_SZ), "abc"), REG_EXPAND_SZ);
        assert_eq!(pick_type(Some(REG_SZ), "abc"), REG_SZ);
    }

    #[test]
    fn name_rule() {
        assert!(validate_name("A_B").is_ok());
        assert!(validate_name(" ").is_err());
        assert!(validate_name("A=B").is_err());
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
