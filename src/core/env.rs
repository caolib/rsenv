//! 环境变量服务：按作用域与权限选择直接写入或提权写入，完成后广播变更。

use super::elevation::{self, ApplyError};
use super::model::{EnvOp, Scope};
use super::registry::{self, RegVar};
use crate::platform;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub system: Vec<RegVar>,
    pub user: Vec<RegVar>,
    /// 非字符串类型的注册表值名（用于覆盖冲突提示，防止静默覆写）
    pub system_other: Vec<String>,
    pub user_other: Vec<String>,
}

impl Snapshot {
    pub fn load() -> anyhow::Result<Snapshot> {
        let sys = registry::read_scope(Scope::System)?;
        let usr = registry::read_scope(Scope::User)?;
        Ok(Snapshot {
            system: sys.vars,
            user: usr.vars,
            system_other: sys.other_names,
            user_other: usr.other_names,
        })
    }

    pub fn vars(&self, scope: Scope) -> &[RegVar] {
        match scope {
            Scope::System => &self.system,
            Scope::User => &self.user,
        }
    }

    pub fn other_names(&self, scope: Scope) -> &[String] {
        match scope {
            Scope::System => &self.system_other,
            Scope::User => &self.user_other,
        }
    }

    pub fn find(&self, scope: Scope, name: &str) -> Option<&RegVar> {
        self.vars(scope).iter().find(|v| v.name.eq_ignore_ascii_case(name))
    }

    /// 该作用域注册表中是否存在任意类型（含非字符串类型）的同名值。
    pub fn has_any_reg_value(&self, scope: Scope, name: &str) -> bool {
        self.find(scope, name).is_some()
            || self
                .other_names(scope)
                .iter()
                .any(|n| n.eq_ignore_ascii_case(name))
    }

    /// 按作用域展开 `%VAR%`：
    /// - 用户作用域：用户变量优先，其次系统变量，最后进程环境；
    /// - 系统作用域：只查系统变量；仅当用户未覆盖同名变量时才回退进程环境（如 `%SystemRoot%`）。
    pub fn lookup_for(&self, scope: Scope, name: &str) -> Option<String> {
        match scope {
            Scope::User => self
                .find(Scope::User, name)
                .or_else(|| self.find(Scope::System, name))
                .map(|v| v.value.clone())
                .or_else(|| std::env::var(name).ok()),
            Scope::System => {
                if let Some(v) = self.find(Scope::System, name) {
                    return Some(v.value.clone());
                }
                if self.find(Scope::User, name).is_some() {
                    return None;
                }
                std::env::var(name).ok()
            }
        }
    }

    /// 展开 `%VAR%` 用（用户视角）：用户变量优先，其次系统变量，最后进程环境。
    pub fn lookup(&self, name: &str) -> Option<String> {
        self.lookup_for(Scope::User, name)
    }

    pub fn expand_for(&self, scope: Scope, s: &str) -> String {
        // 嵌套引用最多展开 4 层
        let mut cur = s.to_string();
        for _ in 0..4 {
            let next = super::path_var::expand_with(&cur, |n| self.lookup_for(scope, n));
            if next == cur {
                break;
            }
            cur = next;
        }
        cur
    }

    pub fn expand(&self, s: &str) -> String {
        self.expand_for(Scope::User, s)
    }
}

/// 执行一批操作。系统作用域在非管理员时通过 UAC 提权（一次）。阻塞，需在后台线程调用。
pub fn apply(scope: Scope, ops: &[EnvOp]) -> Result<(), ApplyError> {
    if ops.is_empty() {
        return Ok(());
    }
    registry::validate_ops(ops)?;
    match scope {
        Scope::System if !elevation::is_elevated() => elevation::run_elevated(ops),
        _ => {
            registry::apply_direct(scope, ops)?;
            platform::broadcast_env_change();
            Ok(())
        }
    }
}

/// 同时执行两个作用域的操作。
/// 先全量校验，再优先执行系统作用域（如需 UAC，用户取消时用户变量保持原样不变），最后执行用户作用域。
pub fn apply_both(system: &[EnvOp], user: &[EnvOp]) -> Result<(), ApplyError> {
    registry::validate_ops(system)?;
    registry::validate_ops(user)?;
    apply(Scope::System, system)?;
    apply(Scope::User, user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_for_isolates_system_from_user() {
        let rv = |n: &str, v: &str| RegVar { name: n.into(), value: v.into(), expand: false };
        let snap = Snapshot {
            system: vec![rv("SHARED", r"C:\sys")],
            user: vec![rv("SHARED", r"C:\usr"), rv("ONLY_USER", r"D:\me")],
            system_other: vec!["DWORD_VAL".into()],
            user_other: vec![],
        };
        assert_eq!(snap.lookup_for(Scope::User, "SHARED").as_deref(), Some(r"C:\usr"));
        assert_eq!(snap.lookup_for(Scope::System, "SHARED").as_deref(), Some(r"C:\sys"));
        assert_eq!(snap.lookup_for(Scope::System, "ONLY_USER"), None);
        assert_eq!(snap.lookup_for(Scope::User, "ONLY_USER").as_deref(), Some(r"D:\me"));
        assert!(snap.has_any_reg_value(Scope::System, "dword_val"));
    }

    #[test]
    fn apply_both_rejects_invalid_before_writing() {
        let res = apply_both(&[EnvOp::set("A=B", "1")], &[EnvOp::set("VALID_NAME", "1")]);
        assert!(res.is_err());
    }
}
