//! 备份：构建、导出、轮转、列表、清理重复、导入计划（覆盖 / 增量）。
//! 备份 JSON 与旧插件 version 1.2.0 格式兼容。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Local, SecondsFormat};
use serde_json::{Value, json};

use super::diff::{PathDiffRow, PathStatus, compare_key, diff_paths};
use super::env::Snapshot;
use super::model::{
    Alternatives, DisabledVars, EnvOp, Group, Scope, Settings, VarEntry, alternatives_from_value,
    disabled_from_value, groups_from_value, groups_to_value, new_id,
};
use super::path_var::{is_path_list_var, merge_paths, split_path_value};
use super::store::AppData;
use crate::platform;

pub const BACKUP_VERSION: &str = "1.2.0";
pub const PREFIX_MANUAL: &str = "rsenv";
pub const PREFIX_CHANGE: &str = "rsenv-change";
pub const PREFIX_BEFORE_IMPORT: &str = "rsenv-before-import";
/// 首次使用时的备份，不参与轮转与去重清理。
pub const PREFIX_INITIAL: &str = "rsenv-initial";

pub fn is_protected(name: &str) -> bool {
    name.starts_with(PREFIX_INITIAL)
}

fn entries(vars: &[super::registry::RegVar]) -> Value {
    Value::Array(
        vars.iter()
            .map(|v| {
                if v.expand {
                    json!({"name": v.name, "value": v.value, "expand": true})
                } else {
                    json!({"name": v.name, "value": v.value})
                }
            })
            .collect(),
    )
}

/// 当前完整配置（不含 exportTime）。
pub fn build_config(data: &AppData, snap: &Snapshot) -> Value {
    json!({
        "version": BACKUP_VERSION,
        "settings": data.settings.to_backup_value(),
        "var_alternatives": data.alternatives.to_value(),
        "disabled_vars": data.disabled.to_value(),
        "groups": groups_to_value(&data.groups),
        "env_vars": {
            "system_vars": entries(&snap.system),
            "user_vars": entries(&snap.user),
        }
    })
}

pub fn with_export_time(mut v: Value) -> Value {
    if let Value::Object(m) = &mut v {
        m.insert(
            "exportTime".into(),
            Value::String(Local::now().to_rfc3339_opts(SecondsFormat::Millis, false)),
        );
    }
    v
}

pub fn file_name(prefix: &str) -> String {
    format!("{prefix}-{}.json", Local::now().format("%Y-%m-%dT%H-%M-%S-%3f"))
}

/// 默认备份目录：`文档\rsenv-backups`。
pub fn default_folder() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("rsenv-backups")
}

pub fn is_backup_value(v: &Value) -> bool {
    let Some(env) = v.get("env_vars") else { return false };
    env.get("system_vars").is_some_and(Value::is_array) || env.get("user_vars").is_some_and(Value::is_array)
}

pub fn read_backup(path: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(path)
        .with_context(|| crate::t!("core-read-failed", path = path.display().to_string()))?;
    let text = text.trim_start_matches('\u{feff}');
    let v: Value = serde_json::from_str(text).context(crate::t!("core-invalid-json"))?;
    if !is_backup_value(&v) {
        bail!("{}", crate::t!("core-invalid-backup-file"));
    }
    Ok(v)
}

pub fn write_json(path: &Path, v: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(v)?;
    std::fs::write(path, text)
        .with_context(|| crate::t!("core-write-failed", path = path.display().to_string()))
}

#[derive(Clone, Debug, Default)]
pub struct ExportResult {
    pub path: PathBuf,
    pub removed: Vec<PathBuf>,
}

/// 导出到目录并按 `max_files` 轮转（旧文件移入回收站）。目录不存在时自动创建。
pub fn export_to_folder(folder: &Path, name: &str, v: &Value, max_files: u32) -> Result<ExportResult> {
    if folder.as_os_str().is_empty() {
        bail!("{}", crate::t!("core-no-export-folder"));
    }
    if folder.exists() && !folder.is_dir() {
        bail!("{}", crate::t!("core-export-not-folder", path = folder.display().to_string()));
    }
    std::fs::create_dir_all(folder)
        .with_context(|| crate::t!("core-create-dir-failed", path = folder.display().to_string()))?;
    let path = folder.join(name);
    write_json(&path, v)?;
    let removed = rotate(folder, max_files)?;
    Ok(ExportResult { path, removed })
}

type Remover<'a> = &'a dyn Fn(&Path) -> Result<()>;

fn trash(p: &Path) -> Result<()> {
    platform::move_to_trash(p)
}

#[derive(Clone, Debug)]
pub struct BackupInfo {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub mtime_ms: i64,
    pub export_ms: Option<i64>,
    pub system_count: usize,
    pub user_count: usize,
    pub system_path_items: usize,
    pub user_path_items: usize,
    pub compare_key: String,
    pub protected: bool,
}

impl BackupInfo {
    pub fn time_ms(&self) -> i64 {
        self.export_ms.unwrap_or(self.mtime_ms)
    }
}

fn parse_time_ms(v: &Value) -> Option<i64> {
    let s = v.get("exportTime")?.as_str()?;
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis())
}

fn var_list(v: &Value, key: &str) -> Vec<VarEntry> {
    v.get("env_vars")
        .and_then(|e| e.get(key))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(VarEntry {
                        name: x.get("name")?.as_str()?.to_string(),
                        value: x.get("value").and_then(Value::as_str).unwrap_or("").to_string(),
                        expand: x.get("expand").and_then(Value::as_bool),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn backup_vars(v: &Value, scope: Scope) -> Vec<VarEntry> {
    var_list(v, if scope == Scope::System { "system_vars" } else { "user_vars" })
}

fn is_path_entry(e: &VarEntry) -> bool {
    e.name.eq_ignore_ascii_case("path") || is_path_list_var(&e.name, &e.value)
}

fn count_path_items(vars: &[VarEntry]) -> usize {
    vars.iter().filter(|e| is_path_entry(e)).map(|e| split_path_value(&e.value).len()).sum()
}

/// 列出目录中的有效备份，最新在前。
pub fn list_backups(folder: &Path) -> Result<Vec<BackupInfo>> {
    if !folder.is_dir() {
        bail!("{}", crate::t!("core-folder-missing", path = folder.display().to_string()));
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let Ok(v) = read_backup(&path) else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        let sys = backup_vars(&v, Scope::System);
        let user = backup_vars(&v, Scope::User);
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        out.push(BackupInfo {
            protected: is_protected(&name),
            name,
            path,
            size: meta.len(),
            mtime_ms,
            export_ms: parse_time_ms(&v),
            system_count: sys.len(),
            user_count: user.len(),
            system_path_items: count_path_items(&sys),
            user_path_items: count_path_items(&user),
            compare_key: compare_key(&v),
        });
    }
    sort_newest_first(&mut out);
    Ok(out)
}

fn sort_newest_first(list: &mut [BackupInfo]) {
    list.sort_by(|a, b| {
        b.time_ms()
            .cmp(&a.time_ms())
            .then(b.mtime_ms.cmp(&a.mtime_ms))
            .then(b.name.cmp(&a.name))
    });
}

/// 保留最新 `max` 个（受保护的首次备份不计入、不删除），其余移入回收站。
pub fn rotate(folder: &Path, max: u32) -> Result<Vec<PathBuf>> {
    rotate_with(folder, max, &trash)
}

fn rotate_with(folder: &Path, max: u32, remove: Remover) -> Result<Vec<PathBuf>> {
    let list = list_backups(folder)?;
    let mut removed = Vec::new();
    for info in list.iter().filter(|i| !i.protected).skip(max.max(1) as usize) {
        remove(&info.path)?;
        removed.push(info.path.clone());
    }
    Ok(removed)
}

#[derive(Clone, Debug, Default)]
pub struct CleanupResult {
    pub removed: Vec<PathBuf>,
    pub duplicate_groups: usize,
    pub current_match_removed: usize,
}

/// 将指定备份文件移入回收站。
pub fn delete_backups(paths: &[PathBuf]) -> Result<usize> {
    let mut n = 0;
    for p in paths {
        trash(p)?;
        n += 1;
    }
    Ok(n)
}

/// 内容相同（忽略 exportTime）的备份只保留最新一份，其余移入回收站。
pub fn cleanup_duplicates(folder: &Path, current_key: &str) -> Result<CleanupResult> {
    cleanup_duplicates_with(folder, current_key, &trash)
}

fn cleanup_duplicates_with(folder: &Path, current_key: &str, remove: Remover) -> Result<CleanupResult> {
    let list = list_backups(folder)?;
    let mut seen: HashSet<&str> = HashSet::new();
    let mut groups: HashSet<&str> = HashSet::new();
    let mut res = CleanupResult::default();
    for info in list.iter().filter(|i| !i.protected) {
        if seen.insert(info.compare_key.as_str()) {
            continue;
        }
        groups.insert(info.compare_key.as_str());
        remove(&info.path)?;
        if info.compare_key == current_key {
            res.current_match_removed += 1;
        }
        res.removed.push(info.path.clone());
    }
    res.duplicate_groups = groups.len();
    Ok(res)
}

// ---------------------------------------------------------------- 导入

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportMode {
    /// 覆盖：用备份替换本地数据，写入备份中的全部变量（不删除当前多出的变量）。
    Overwrite,
    /// 增量：只补充缺失项，Path 类变量按项合并。
    Incremental,
}

#[derive(Clone, Debug, Default)]
pub struct ImportPlan {
    pub settings: Settings,
    pub alternatives: Alternatives,
    pub disabled: DisabledVars,
    pub groups: Vec<Group>,
    pub system_ops: Vec<EnvOp>,
    pub user_ops: Vec<EnvOp>,
    pub summary: Vec<String>,
}

pub fn plan_import(mode: ImportMode, backup: &Value, data: &AppData, snap: &Snapshot) -> ImportPlan {
    match mode {
        ImportMode::Overwrite => plan_overwrite(backup, data, snap),
        ImportMode::Incremental => plan_incremental(backup, data, snap),
    }
}

fn folder_usable(s: &str) -> bool {
    !s.trim().is_empty() && Path::new(s.trim()).is_dir()
}

fn ops_mut(plan: &mut ImportPlan, scope: Scope) -> &mut Vec<EnvOp> {
    match scope {
        Scope::System => &mut plan.system_ops,
        Scope::User => &mut plan.user_ops,
    }
}

fn plan_overwrite(backup: &Value, data: &AppData, snap: &Snapshot) -> ImportPlan {
    let mut plan = ImportPlan {
        settings: data.settings.clone(),
        alternatives: data.alternatives.clone(),
        disabled: data.disabled.clone(),
        groups: data.groups.clone(),
        ..Default::default()
    };
    if let Some(s) = backup.get("settings") {
        let keep_folder = plan.settings.default_export_folder.clone();
        let layout = plan.settings.layout_mode;
        plan.settings.merge_from_value(s);
        plan.settings.layout_mode = layout;
        if !folder_usable(&plan.settings.default_export_folder) {
            plan.settings.default_export_folder = keep_folder;
        }
        plan.summary.push(crate::t!("core-import-settings-overwritten").into());
    }
    if let Some(a) = backup.get("var_alternatives") {
        plan.alternatives = alternatives_from_value(a);
        plan.summary.push(crate::t!("core-import-alternatives-overwritten").into());
    }
    if let Some(g) = backup.get("groups") {
        plan.groups = groups_from_value(g);
        plan.summary.push(crate::t!("core-import-groups", n = plan.groups.len()));
    }
    if let Some(d) = backup.get("disabled_vars") {
        plan.disabled = disabled_from_value(d);
    }
    for scope in Scope::ALL {
        let disabled: Vec<String> = plan.disabled.get(scope).keys().cloned().collect();
        let mut deleted = 0;
        for name in &disabled {
            if let Some(cur) = snap.find(scope, name) {
                ops_mut(&mut plan, scope).push(EnvOp::delete(cur.name.clone()));
                deleted += 1;
            }
        }
        let mut changed = 0;
        for e in backup_vars(backup, scope) {
            if super::registry::validate_name(&e.name).is_err()
                || super::registry::validate_value(&e.value).is_err()
            {
                continue;
            }
            if disabled.iter().any(|d| d.eq_ignore_ascii_case(&e.name)) {
                continue;
            }
            if snap
                .find(scope, &e.name)
                .is_some_and(|cur| cur.value == e.value && (e.expand != Some(true) || cur.expand))
            {
                continue;
            }
            ops_mut(&mut plan, scope).push(EnvOp::set_with_expand(e.name, e.value, e.expand));
            changed += 1;
        }
        plan.summary.push(crate::t!(
            "core-import-vars-written",
            scope = scope.label(),
            n = changed
        ));
        if deleted > 0 {
            plan.summary.push(crate::t!(
                "core-import-vars-deleted",
                scope = scope.label(),
                n = deleted
            ));
        }
    }
    plan
}

fn plan_incremental(backup: &Value, data: &AppData, snap: &Snapshot) -> ImportPlan {
    let mut plan = ImportPlan {
        settings: data.settings.clone(),
        alternatives: data.alternatives.clone(),
        disabled: data.disabled.clone(),
        groups: data.groups.clone(),
        ..Default::default()
    };
    if let Some(s) = backup.get("settings") {
        let other = Settings::from_value(s);
        for k in other.sensitive_keywords {
            if !plan.settings.sensitive_keywords.contains(&k) {
                plan.settings.sensitive_keywords.push(k);
            }
        }
        if plan.settings.default_export_folder.trim().is_empty() && folder_usable(&other.default_export_folder) {
            plan.settings.default_export_folder = other.default_export_folder;
        }
    }
    let mut alt_added = 0;
    if let Some(a) = backup.get("var_alternatives") {
        let incoming = alternatives_from_value(a);
        for scope in Scope::ALL {
            for (name, list) in incoming.get(scope) {
                let cur = plan.alternatives.get_mut(scope);
                if !cur.keys().any(|k| k.eq_ignore_ascii_case(name)) {
                    cur.insert(name.clone(), list.clone());
                    alt_added += 1;
                }
            }
        }
    }
    let mut disabled_added = 0;
    if let Some(d) = backup.get("disabled_vars") {
        let incoming = disabled_from_value(d);
        for scope in Scope::ALL {
            for (name, item) in incoming.get(scope) {
                if plan.disabled.get(scope).keys().any(|k| k.eq_ignore_ascii_case(name)) {
                    continue;
                }
                // 当前注册表中已存在的同名变量保持启用，避免误删
                if snap.find(scope, name).is_some() {
                    continue;
                }
                plan.disabled.get_mut(scope).insert(name.clone(), item.clone());
                disabled_added += 1;
            }
        }
    }
    let mut groups_added = 0;
    if let Some(g) = backup.get("groups") {
        for mut group in groups_from_value(g) {
            let exists = plan
                .groups
                .iter()
                .any(|x| x.scope == group.scope && x.name.to_lowercase() == group.name.to_lowercase());
            if !exists {
                group.id = new_id();
                plan.groups.push(group);
                groups_added += 1;
            }
        }
    }
    for scope in Scope::ALL {
        let (mut added, mut merged) = (0, 0);
        for e in backup_vars(backup, scope) {
            if super::registry::validate_name(&e.name).is_err()
                || super::registry::validate_value(&e.value).is_err()
            {
                continue;
            }
            if plan.disabled.get(scope).keys().any(|k| k.eq_ignore_ascii_case(&e.name)) {
                continue;
            }
            match snap.find(scope, &e.name) {
                None => {
                    ops_mut(&mut plan, scope).push(EnvOp::set_with_expand(e.name, e.value, e.expand));
                    added += 1;
                }
                Some(cur) => {
                    let cur_entry = VarEntry {
                        name: cur.name.clone(),
                        value: cur.value.clone(),
                        expand: cur.expand.then_some(true),
                    };
                    if !(is_path_entry(&cur_entry) || is_path_entry(&e)) {
                        continue;
                    }
                    let base = split_path_value(&cur.value);
                    let next = merge_paths(&base, &split_path_value(&e.value));
                    if next.len() != base.len() {
                        let expand = cur.expand.then_some(true).or(e.expand);
                        ops_mut(&mut plan, scope).push(EnvOp::set_with_expand(
                            cur.name.clone(),
                            next.join(";"),
                            expand,
                        ));
                        merged += 1;
                    }
                }
            }
        }
        plan.summary.push(crate::t!(
            "core-import-vars-added",
            scope = scope.label(),
            added = added,
            merged = merged
        ));
    }
    plan.summary.push(crate::t!(
        "core-import-summary",
        alts = alt_added,
        disabled = disabled_added,
        groups = groups_added
    ));
    plan
}

// ---------------------------------------------------------------- 对比视图

#[derive(Clone, Debug)]
pub struct PathVarDiff {
    pub scope: Scope,
    pub name: String,
    pub rows: Vec<PathDiffRow>,
    pub added: usize,
    pub removed: usize,
}

/// 两份配置中 Path 类变量的逐项差异（只返回有变化的）。
pub fn path_var_diffs(old: &Value, new: &Value) -> Vec<PathVarDiff> {
    let mut out = Vec::new();
    for scope in Scope::ALL {
        let a = backup_vars(old, scope);
        let b = backup_vars(new, scope);
        let mut names: Vec<String> = Vec::new();
        for e in a.iter().chain(b.iter()).filter(|e| is_path_entry(e)) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&e.name)) {
                names.push(e.name.clone());
            }
        }
        for name in names {
            let get = |list: &[VarEntry]| {
                list.iter()
                    .find(|e| e.name.eq_ignore_ascii_case(&name))
                    .map(|e| split_path_value(&e.value))
                    .unwrap_or_default()
            };
            let rows = diff_paths(&get(&a), &get(&b));
            let added = rows.iter().filter(|r| r.status == PathStatus::Added).count();
            let removed = rows.iter().filter(|r| r.status == PathStatus::Removed).count();
            if added + removed > 0 {
                out.push(PathVarDiff { scope, name, rows, added, removed });
            }
        }
    }
    out
}

/// 去掉 Path 类变量与 exportTime，供 JSON diff 使用（Path 单独展示）。
pub fn without_path_vars(v: &Value) -> Value {
    let mut c = v.clone();
    if let Value::Object(m) = &mut c {
        m.remove("exportTime");
    }
    if let Some(env) = c.get_mut("env_vars").and_then(Value::as_object_mut) {
        for key in ["system_vars", "user_vars"] {
            if let Some(Value::Array(arr)) = env.get_mut(key) {
                arr.retain(|x| {
                    let name = x.get("name").and_then(Value::as_str).unwrap_or("");
                    let value = x.get("value").and_then(Value::as_str).unwrap_or("");
                    !is_path_entry(&VarEntry { name: name.into(), value: value.into(), expand: None })
                });
            }
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::DisabledVar;
    use crate::core::registry::RegVar;

    fn snap() -> Snapshot {
        let rv = |n: &str, v: &str| RegVar { name: n.into(), value: v.into(), expand: false };
        Snapshot {
            system: vec![rv("Path", r"C:\a;C:\b"), rv("JAVA_HOME", r"C:\jdk")],
            user: vec![rv("FOO", "1")],
            ..Default::default()
        }
    }

    fn backup() -> Value {
        json!({
            "version": "1.2.0",
            "exportTime": "2026-12-22T10:00:00.000Z",
            "settings": {"theme": "dark", "sensitiveKeywords": ["extra"], "defaultExportFolder": "Z:\\nope"},
            "var_alternatives": {"user": {"FOO": [{"value": "2", "note": ""}]}},
            "disabled_vars": {"user": {"OLD": {"value": "x", "disabledAt": 1}}},
            "groups": [{"id": "1", "name": "G", "scope": "user", "variables": ["FOO"], "schemes": []}],
            "env_vars": {
                "system_vars": [{"name": "PATH", "value": "C:\\b;C:\\c"}, {"name": "JAVA_HOME", "value": "C:\\jdk"}],
                "user_vars": [{"name": "FOO", "value": "9"}, {"name": "BAR", "value": "b"}]
            }
        })
    }

    #[test]
    fn overwrite_plan() {
        let data = AppData::default();
        let p = plan_import(ImportMode::Overwrite, &backup(), &data, &snap());
        assert_eq!(p.settings.theme, crate::core::model::ThemeMode::Dark);
        assert_eq!(p.settings.default_export_folder, "", "不存在的目录不覆盖");
        assert_eq!(p.groups.len(), 1);
        assert_eq!(p.system_ops, vec![EnvOp::set("PATH", r"C:\b;C:\c")]);
        assert_eq!(p.user_ops, vec![EnvOp::set("FOO", "9"), EnvOp::set("BAR", "b")]);
        assert!(p.disabled.user.contains_key("OLD"));
    }

    #[test]
    fn overwrite_preserves_expand_skips_invalid_and_counts_deletes() {
        let snap = Snapshot {
            system: vec![RegVar { name: "EXP".into(), value: "plain".into(), expand: true }],
            user: vec![RegVar { name: "TO_DISABLE".into(), value: "v".into(), expand: false }],
            ..Default::default()
        };
        let exported = build_config(&AppData::default(), &snap);
        assert_eq!(exported["env_vars"]["system_vars"][0]["expand"], true);

        let incoming = json!({
            "version": "1.2.0",
            "disabled_vars": {"user": {"to_disable": {"value": "v", "disabledAt": 1}}},
            "env_vars": {
                "system_vars": [
                    {"name": "EXP2", "value": "plain", "expand": true},
                    {"name": "BAD=NAME", "value": "x"},
                    {"name": " SPACE ", "value": "x"}
                ],
                "user_vars": []
            }
        });
        let p = plan_import(ImportMode::Overwrite, &incoming, &AppData::default(), &snap);
        assert_eq!(
            p.system_ops,
            vec![EnvOp::set_with_expand("EXP2", "plain", Some(true))]
        );
        assert_eq!(p.user_ops, vec![EnvOp::delete("TO_DISABLE")]);
        assert!(p.summary.iter().any(|s| s.contains("删除 1") || s.contains("deleted: 1")));
    }

    #[test]
    fn incremental_plan() {
        let mut data = AppData::default();
        data.disabled.user.insert("X".into(), DisabledVar { value: "1".into(), disabled_at: 0 });
        let p = plan_import(ImportMode::Incremental, &backup(), &data, &snap());
        assert_eq!(p.settings.theme, crate::core::model::ThemeMode::System);
        assert!(p.settings.sensitive_keywords.contains(&"extra".to_string()));
        assert_eq!(p.system_ops, vec![EnvOp::set("Path", r"C:\a;C:\b;C:\c")]);
        assert_eq!(p.user_ops, vec![EnvOp::set("BAR", "b")]);
        assert!(p.alternatives.user.contains_key("FOO"));
        assert!(p.disabled.user.contains_key("OLD") && p.disabled.user.contains_key("X"));
        assert_eq!(p.groups.len(), 1);
    }

    #[test]
    fn path_diff_and_strip() {
        let cur = build_config(&AppData::default(), &snap());
        let diffs = path_var_diffs(&cur, &backup());
        assert_eq!(diffs.len(), 1);
        assert_eq!((diffs[0].added, diffs[0].removed), (1, 1));
        let stripped = without_path_vars(&backup());
        assert_eq!(stripped["env_vars"]["system_vars"].as_array().unwrap().len(), 1);
        assert!(stripped.get("exportTime").is_none());
    }

    #[test]
    fn export_rotate_cleanup() {
        let dir = std::env::temp_dir().join(format!("rsenv-backup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rm: Remover = &|p: &Path| Ok(std::fs::remove_file(p)?);
        std::fs::create_dir_all(&dir).unwrap();
        let v = with_export_time(build_config(&AppData::default(), &snap()));
        write_json(&dir.join("rsenv-initial-x.json"), &v).unwrap();
        for i in 0..3 {
            let mut vi = v.clone();
            vi["exportTime"] = json!(format!("2026-12-22T10:00:0{i}.000+08:00"));
            write_json(&dir.join(format!("rsenv-{i}.json")), &vi).unwrap();
            rotate_with(&dir, 2, rm).unwrap();
        }
        let list = list_backups(&dir).unwrap();
        let names: Vec<&str> = list.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"rsenv-initial-x.json"), "首次备份受保护");
        assert_eq!(list.iter().filter(|i| !i.protected).count(), 2);
        assert_eq!(list.iter().find(|i| !i.protected).unwrap().name, "rsenv-2.json");
        let res = cleanup_duplicates_with(&dir, &compare_key(&v), rm).unwrap();
        assert_eq!(res.removed.len(), 1);
        assert_eq!(res.current_match_removed, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
