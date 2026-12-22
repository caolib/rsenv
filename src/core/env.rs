//! 环境变量服务：按作用域与权限选择直接写入或提权写入，完成后广播变更。

use super::elevation::{self, ApplyError};
use super::model::{EnvOp, Scope};
use super::registry::{self, RegVar};
use crate::platform;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub system: Vec<RegVar>,
    pub user: Vec<RegVar>,
}

impl Snapshot {
    pub fn load() -> anyhow::Result<Snapshot> {
        Ok(Snapshot {
            system: registry::read_vars(Scope::System)?,
            user: registry::read_vars(Scope::User)?,
        })
    }

    pub fn vars(&self, scope: Scope) -> &[RegVar] {
        match scope {
            Scope::System => &self.system,
            Scope::User => &self.user,
        }
    }

    pub fn find(&self, scope: Scope, name: &str) -> Option<&RegVar> {
        self.vars(scope).iter().find(|v| v.name.eq_ignore_ascii_case(name))
    }

    /// 展开 `%VAR%` 用：用户变量优先，其次系统变量，最后进程环境。
    pub fn lookup(&self, name: &str) -> Option<String> {
        self.find(Scope::User, name)
            .or_else(|| self.find(Scope::System, name))
            .map(|v| v.value.clone())
            .or_else(|| std::env::var(name).ok())
    }

    pub fn expand(&self, s: &str) -> String {
        // 嵌套引用最多展开 4 层
        let mut cur = s.to_string();
        for _ in 0..4 {
            let next = super::path_var::expand_with(&cur, |n| self.lookup(n));
            if next == cur {
                break;
            }
            cur = next;
        }
        cur
    }
}

/// 执行一批操作。系统作用域在非管理员时通过 UAC 提权（一次）。阻塞，需在后台线程调用。
pub fn apply(scope: Scope, ops: &[EnvOp]) -> Result<(), ApplyError> {
    if ops.is_empty() {
        return Ok(());
    }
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
pub fn apply_both(system: &[EnvOp], user: &[EnvOp]) -> Result<(), ApplyError> {
    apply(Scope::User, user)?;
    apply(Scope::System, system)
}
