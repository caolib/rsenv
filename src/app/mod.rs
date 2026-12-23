//! 应用状态与顶层布局。

pub mod config;
pub mod diff_view;
pub mod groups;
pub mod highlight;
pub mod home;
pub mod logic;
pub mod ops;
pub mod update;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use cpui::{App, AppControl, Appearance, Color, IconName, Key, Theme, ToastPosition, Ui, Window};
use serde_json::Value;

use crate::core::backup::{self, BackupInfo};
use crate::core::elevation::{self, ApplyError};
use crate::core::env::Snapshot;
use crate::core::model::{Scope, ThemeMode};
use crate::core::path_var::split_path_value;
use crate::core::store::{AppData, Store};
use crate::platform;

use config::{BackupDiffState, PendingImport};
use groups::{GroupDraft, SchemeDraft};
use home::{GlobalCheckState, OverwriteKind, PathCheckState, PathDiffState, VarEditor};
use logic::{PathCache, SearchHit};
use ops::{BackupKind, Change, Effect, TaskDone, Tasks};
use update::UpdatePhase;

cpui::actions! {
    /// 应用快捷键命令。
    pub enum Cmd {
        /// 聚焦搜索框
        Find = "find",
        /// 刷新环境变量
        Refresh = "refresh",
        /// 新建变量
        NewVar = "new-var",
        /// 保存当前抽屉
        Save = "save",
    }
}

/// 默认快捷键映射。
pub fn keymap() -> cpui::Keymap {
    cpui::Keymap::new()
        .bind("mod-f", Cmd::Find)
        .bind("f5", Cmd::Refresh)
        .bind("mod-n", Cmd::NewVar)
        .bind("mod-s", Cmd::Save)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Env,
    Path,
    Groups,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    Pending,
    Running,
    Failed(String),
    Done,
}

#[derive(Clone, Copy, Debug)]
pub enum ToastTone {
    Info,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Debug)]
pub struct ToastMsg {
    pub tone: ToastTone,
    pub title: String,
    pub desc: Option<String>,
}

pub struct RsenvApp {
    pub store: Store,
    pub data: AppData,
    pub snap: Snapshot,
    pub snap_err: Option<String>,
    pub tasks: Tasks,
    pub page: Page,
    /// 应用图标（关于页与设置窗口图标）
    pub logo: Option<cpui::Bitmap>,
    pub is_admin: bool,
    /// 首次备份门禁：完成前应用只读
    pub gate: Gate,
    pub gate_folder: PathBuf,
    pub toasts: Vec<ToastMsg>,
    pub pending_effects: Vec<Effect>,
    pub applied_theme: Option<(ThemeMode, String, crate::core::model::Language, u32)>,
    /// 上次自动刷新环境变量的时间
    pub last_refresh: std::time::Instant,
    /// 窗口几何变化后延迟写入本地存储的时间点
    pub window_save_at: Option<std::time::Instant>,

    // ---------------- 主页
    pub query: String,
    /// 当前页面的搜索跳转点（每帧按页面重新计算）
    pub search_hits: Vec<SearchHit>,
    pub search_hit: usize,
    /// 需要滚动到该命中项的标记（查询变化、切换页面或导航时设置）
    pub search_pending_scroll: Option<SearchHit>,
    /// 上次计算命中时的 (页面, 搜索词)，变化时回到第一个命中
    pub search_seen: (Page, String),
    /// 表格视图各面板上次选中的行
    pub table_selected: HashMap<Scope, Option<usize>>,
    pub path_cache: PathCache,
    pub path_edits: HashMap<(Scope, String), Vec<String>>,
    /// 开始编辑某个 Path 变量时的基准值，用于保存时检测是否已被外部程序修改
    pub path_bases: HashMap<(Scope, String), String>,
    pub path_open: HashMap<(Scope, String), bool>,
    pub show_full: HashSet<(Scope, String)>,
    pub var_editor: Option<VarEditor>,
    pub pending_delete: Option<(Scope, String)>,
    pub pending_overwrite: Option<OverwriteKind>,
    /// 待用户确认的外部 Path 变更冲突：(scope, name, disabled, value)
    pub pending_path_conflict: Option<(Scope, String, bool, String)>,
    pub path_check: Option<PathCheckState>,
    pub path_diff: Option<PathDiffState>,
    pub global_check: Option<GlobalCheckState>,

    // ---------------- 变量组
    pub group_query: String,
    pub group_draft: Option<GroupDraft>,
    pub scheme_draft: Option<SchemeDraft>,
    pub pending_delete_group: Option<String>,
    pub pending_delete_scheme: Option<(String, String)>,

    // ---------------- 配置
    pub hex_input: String,
    pub font_input: String,
    pub new_keyword: String,
    pub backup_time_full: bool,
    pub backup_page: usize,
    pub backups: Option<(PathBuf, Vec<BackupInfo>)>,
    pub backups_stale: bool,
    pub backups_error: Option<String>,
    pub pending_import: Option<PendingImport>,
    pub backup_diff: Option<BackupDiffState>,
    pub pending_cleanup: bool,
    /// 备份列表中勾选的备份文件路径
    pub backup_selected: HashSet<PathBuf>,
    /// 待确认删除的备份路径
    pub pending_delete_backups: Option<Vec<PathBuf>>,

    // ---------------- 软件更新
    pub update: UpdatePhase,
    pub update_relaunch: bool,
    pub update_exit_spawned: bool,
    pub update_checked_this_run: bool,
    /// 最近一次自动检查的 Unix 时间（秒），仅内存中，用于失败后避免反复请求
    pub update_auto_attempt: i64,
    pub app_started: std::time::Instant,
    /// 由安装包安装时当前 exe 的路径；开发运行/便携版为 None
    pub installed_exe: Option<PathBuf>,
    pub update_mirror_input: String,
}

impl RsenvApp {
    pub fn new() -> RsenvApp {
        let store = Store::default_location()
            .unwrap_or_else(|_| Store::at(std::env::temp_dir().join("rsenv").join("data.json")));
        let data = store.load();
        let (snap, snap_err) = match Snapshot::load() {
            Ok(s) => (s, None),
            Err(e) => (
                Snapshot::default(),
                Some(crate::t!("app-load-env-failed", error = format!("{e:#}"))),
            ),
        };
        let gate = if data.ui.first_use_done { Gate::Done } else { Gate::Pending };
        let hex_input = data.settings.primary_color.clone();
        let font_input = data.settings.font_family.clone();
        let mirror_input = data.settings.update_mirror.clone();
        let gate_folder = backup::default_folder();
        RsenvApp {
            store,
            data,
            snap,
            snap_err,
            tasks: Tasks::default(),
            page: Page::Env,
            logo: cpui::Bitmap::from_png(include_bytes!("../../assets/logo.png")).ok(),
            is_admin: elevation::is_elevated(),
            gate,
            gate_folder,
            toasts: Vec::new(),
            pending_effects: Vec::new(),
            applied_theme: None,
            last_refresh: std::time::Instant::now(),
            window_save_at: None,
            query: String::new(),
            search_hits: Vec::new(),
            search_hit: 0,
            search_pending_scroll: None,
            search_seen: (Page::Env, String::new()),
            table_selected: HashMap::new(),
            path_cache: PathCache::default(),
            path_edits: HashMap::new(),
            path_bases: HashMap::new(),
            path_open: HashMap::new(),
            show_full: HashSet::new(),
            var_editor: None,
            pending_delete: None,
            pending_overwrite: None,
            pending_path_conflict: None,
            path_check: None,
            path_diff: None,
            global_check: None,
            group_query: String::new(),
            group_draft: None,
            scheme_draft: None,
            pending_delete_group: None,
            pending_delete_scheme: None,
            hex_input,
            font_input,
            new_keyword: String::new(),
            backup_time_full: false,
            backup_page: 0,
            backups: None,
            backups_stale: true,
            backups_error: None,
            pending_import: None,
            backup_diff: None,
            pending_cleanup: false,
            backup_selected: HashSet::new(),
            pending_delete_backups: None,
            update: UpdatePhase::Idle,
            update_relaunch: false,
            update_exit_spawned: false,
            update_checked_this_run: false,
            update_auto_attempt: 0,
            app_started: std::time::Instant::now(),
            installed_exe: crate::core::updater::installed_exe(),
            update_mirror_input: mirror_input,
        }
    }

    // ------------------------------------------------------------ 通用

    // ------------------------------------------------------------ 搜索定位

    pub fn current_search_hit(&self) -> Option<SearchHit> {
        self.search_hits.get(self.search_hit).cloned()
    }

    /// 若待滚动标记正是 `hit`，消费它并返回 true。
    pub fn take_pending_scroll(&mut self, hit: &SearchHit) -> bool {
        if self.search_pending_scroll.as_ref() == Some(hit) {
            self.search_pending_scroll = None;
            true
        } else {
            false
        }
    }

    fn sync_search(&mut self) {
        let seen = (self.page, self.query.clone());
        let changed = self.search_seen != seen;
        if changed {
            self.search_seen = seen;
            self.search_hit = 0;
        }
        self.search_hits = self.compute_search_hits();
        if self.search_hits.is_empty() {
            self.search_hit = 0;
        } else if self.search_hit >= self.search_hits.len() {
            self.search_hit = self.search_hits.len() - 1;
        }
        if changed {
            self.search_pending_scroll = self.search_hits.get(self.search_hit).cloned();
        }
    }

    fn compute_search_hits(&self) -> Vec<SearchHit> {
        let mut hits = Vec::new();
        if self.query.is_empty() {
            return hits;
        }
        let q = self.query.to_lowercase();
        match self.page {
            Page::Env => {
                for scope in Scope::ALL {
                    for v in logic::merged_vars(&self.snap, &self.data, scope) {
                        if v.name.eq_ignore_ascii_case("path") {
                            continue;
                        }
                        let masked = self.data.settings.is_sensitive(&v.name)
                            && !self.show_full.contains(&(v.scope, v.name.clone()));
                        if logic::matches_visible(&v, &self.query, masked) {
                            hits.push(SearchHit::Var { scope: v.scope, name: v.name });
                        }
                    }
                }
            }
            Page::Path => {
                for scope in Scope::ALL {
                    for v in logic::merged_vars(&self.snap, &self.data, scope) {
                        if !v.name.eq_ignore_ascii_case("path") || !logic::matches(&v, &self.query) {
                            continue;
                        }
                        let items = self
                            .path_edits
                            .get(&(v.scope, v.name.clone()))
                            .cloned()
                            .unwrap_or_else(|| split_path_value(&v.value));
                        for (index, item) in items.iter().enumerate() {
                            if item.to_lowercase().contains(&q) {
                                hits.push(SearchHit::PathItem {
                                    scope: v.scope,
                                    name: v.name.clone(),
                                    index,
                                });
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        hits
    }

    fn step_search(&mut self, delta: isize) {
        let total = self.search_hits.len();
        if total == 0 {
            return;
        }
        let cur = self.search_hit.min(total - 1) as isize;
        self.search_hit = (cur + delta).rem_euclid(total as isize) as usize;
        self.search_pending_scroll = self.search_hits.get(self.search_hit).cloned();
    }

    pub fn toast(&mut self, tone: ToastTone, title: impl Into<String>, desc: Option<String>) {
        self.toasts.push(ToastMsg {
            tone,
            title: title.into(),
            desc,
        });
    }

    pub fn save_store(&mut self) {
        if let Err(e) = self.store.save(&self.data) {
            self.toast(
                ToastTone::Danger,
                crate::t!("app-save-local-failed"),
                Some(format!("{e:#}")),
            );
        }
    }

    pub fn reload_snapshot(&mut self) -> bool {
        match Snapshot::load() {
            Ok(s) => {
                self.snap = s;
                self.snap_err = None;
                true
            }
            Err(e) => {
                self.snap_err = Some(crate::t!("app-load-env-failed", error = format!("{e:#}")));
                false
            }
        }
    }

    pub fn refresh(&mut self) {
        self.reload_snapshot();
        self.path_cache.clear();
        self.prune_path_edits();
        self.is_admin = elevation::is_elevated();
        self.toast(ToastTone::Info, crate::t!("app-refreshed"), None);
    }

    /// 定时静默刷新：仅在注册表内容变化时更新快照与缓存，不打扰用户编辑。
    fn auto_refresh(&mut self) {
        match Snapshot::load() {
            Ok(s) => {
                if s == self.snap && self.snap_err.is_none() {
                    return;
                }
                self.snap = s;
                self.snap_err = None;
            }
            Err(e) => {
                let msg = crate::t!("app-load-env-failed", error = format!("{e:#}"));
                if self.snap_err.as_deref() != Some(msg.as_str()) {
                    self.snap_err = Some(msg);
                }
                return;
            }
        }
        self.path_cache.clear();
        self.prune_path_edits();
        self.is_admin = elevation::is_elevated();
    }

    fn poll_auto_refresh(&mut self, ui: &mut Ui<'_>) {
        const INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
        let now = std::time::Instant::now();
        if now.saturating_duration_since(self.last_refresh) >= INTERVAL {
            self.last_refresh = now;
            self.auto_refresh();
        }
        let elapsed = std::time::Instant::now().saturating_duration_since(self.last_refresh);
        ui.request_repaint_after(INTERVAL.saturating_sub(elapsed));
    }

    /// 丢弃与最新数据一致的 Path 编辑；保留尚未保存的编辑。
    fn prune_path_edits(&mut self) {
        let keys: Vec<_> = self.path_edits.keys().cloned().collect();
        for k in keys {
            let value = logic::merged_vars(&self.snap, &self.data, k.0)
                .into_iter()
                .find(|v| v.name.eq_ignore_ascii_case(&k.1))
                .map(|v| v.value);
            let keep = match (&value, self.path_edits.get(&k)) {
                (Some(val), Some(items)) => logic::path_dirty(items, val),
                _ => false,
            };
            if !keep {
                self.path_edits.remove(&k);
                self.path_bases.remove(&k);
            }
        }
    }

    /// 提交一次注册表/本地数据变更。门禁未完成或已有变更在执行时拒绝。
    pub fn submit(&mut self, change: Change) -> bool {
        if self.gate != Gate::Done {
            self.toast(ToastTone::Warning, crate::t!("app-gate-readonly-toast"), None);
            return false;
        }
        if !self.tasks.apply(change) {
            self.toast(ToastTone::Warning, crate::t!("app-busy"), None);
            return false;
        }
        true
    }

    /// 本帧是否已排队打开指定对话框。
    pub fn pending_open(&self, key: &str) -> bool {
        self.pending_effects
            .iter()
            .any(|e| matches!(e, Effect::OpenDialog(k) if *k == key))
    }

    /// 本帧是否已排队关闭指定对话框。
    pub fn pending_close(&self, key: &str) -> bool {
        self.pending_effects
            .iter()
            .any(|e| matches!(e, Effect::CloseDialog(k) if *k == key))
    }

    /// 默认导出文件夹（未设置时回退到 文档\rsenv-backups）。
    pub fn export_folder(&self) -> PathBuf {
        let s = self.data.settings.default_export_folder.trim();
        if s.is_empty() {
            backup::default_folder()
        } else {
            PathBuf::from(s)
        }
    }

    /// 当前完整配置（用于比较/备份）。
    pub fn current_config(&self) -> Value {
        backup::build_config(&self.data, &self.snap)
    }

    fn auto_backup(&mut self) {
        let folder = self.data.settings.default_export_folder.trim().to_string();
        if folder.is_empty() {
            self.toast(ToastTone::Warning, crate::t!("app-auto-backup-no-folder"), None);
            return;
        }
        let config = backup::with_export_time(backup::build_config(&self.data, &self.snap));
        let max = self.data.settings.backup_max_files;
        self.tasks.backup(
            BackupKind::Auto,
            PathBuf::from(folder),
            backup::file_name(backup::PREFIX_CHANGE),
            config,
            max,
        );
    }

    fn start_initial_backup(&mut self, folder: PathBuf) {
        if self.gate == Gate::Running {
            return;
        }
        // 启动读取注册表失败时先重读，仍失败则阻止写出空的首次备份
        if self.snap_err.is_some() && !self.reload_snapshot() {
            let err = self.snap_err.clone().unwrap_or_default();
            self.gate = Gate::Failed(err);
            self.gate_folder = folder;
            self.pending_effects.push(Effect::OpenDialog("gate"));
            return;
        }
        self.gate = Gate::Running;
        self.gate_folder = folder.clone();
        let config = backup::with_export_time(backup::build_config(&self.data, &self.snap));
        self.tasks.backup(
            BackupKind::Initial,
            folder,
            backup::file_name(backup::PREFIX_INITIAL),
            config,
            u32::MAX,
        );
    }

    pub fn begin_import(&mut self, path: PathBuf) {
        match backup::read_backup(&path) {
            Ok(value) => {
                self.pending_import = Some(PendingImport {
                    path,
                    value,
                    mode: backup::ImportMode::Overwrite,
                });
                self.pending_effects.push(Effect::OpenDialog("import"));
            }
            Err(e) => self.toast(
                ToastTone::Danger,
                crate::t!("app-backup-read-failed"),
                Some(format!("{e:#}")),
            ),
        }
    }

    // ------------------------------------------------------------ 任务结果

    fn sample_window_state(&mut self, ui: &mut Ui<'_>) {
        if ui.window() != Window::MAIN || !self.data.settings.remember_window_geometry {
            self.window_save_at = None;
            return;
        }
        let now = std::time::Instant::now();
        if let Some(at) = self.window_save_at {
            if now >= at {
                self.save_store();
                self.window_save_at = None;
            } else {
                // 每帧都重新安排唤醒，避免被其他定时器覆盖
                ui.request_repaint_after(at.saturating_duration_since(now));
            }
        }
        let maximized = ui.window_maximized();
        let mut w = self.data.ui.window;
        if maximized {
            w.maximized = true;
        } else {
            w.maximized = false;
            let (width, height) = ui.window_size();
            if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
                w.width = Some(width);
                w.height = Some(height);
            }
            if let Some((x, y)) = ui.window_position() {
                if x.is_finite() && y.is_finite() {
                    w.x = Some(x);
                    w.y = Some(y);
                }
            }
        }
        if w != self.data.ui.window {
            self.data.ui.window = w;
            // 移动/缩放过程中防抖，停止后延迟写入磁盘（即使进程被强制结束也能恢复）
            let delay = std::time::Duration::from_millis(400);
            self.window_save_at = Some(now + delay);
            ui.request_repaint_after(delay);
        }
    }

    fn process_tasks(&mut self) {
        for done in self.tasks.poll() {
            match done {
                TaskDone::Applied {
                    result,
                    on_success,
                    success_msg,
                    backup,
                    effects,
                } => {
                    let reloaded = self.reload_snapshot();
                    self.path_cache.clear();
                    match result {
                        Ok(()) => {
                            if let Some(f) = on_success {
                                f(&mut self.data);
                            }
                            self.save_store();
                            self.prune_path_edits();
                            self.pending_effects.extend(effects);
                            if !success_msg.is_empty() {
                                self.toast(ToastTone::Success, success_msg, None);
                            }
                            self.backups_stale = true;
                            if backup {
                                if reloaded {
                                    self.auto_backup();
                                } else {
                                    self.toast(
                                        ToastTone::Warning,
                                        crate::t!("app-auto-backup-skipped-reload"),
                                        None,
                                    );
                                }
                            }
                        }
                        Err(ApplyError::Cancelled) => {
                            let _ = on_success;
                            self.prune_path_edits();
                            self.toast(
                                ToastTone::Warning,
                                crate::t!("app-op-cancelled"),
                                Some(crate::t!("app-op-cancelled-desc").to_string()),
                            );
                        }
                        Err(ApplyError::Failed(msg)) => {
                            let _ = on_success;
                            self.prune_path_edits();
                            self.toast(ToastTone::Danger, crate::t!("app-op-failed"), Some(msg));
                        }
                    }
                }
                TaskDone::Backup { kind, result } => match kind {
                    BackupKind::Initial => match result {
                        Ok(r) => {
                            self.gate = Gate::Done;
                            self.data.ui.first_use_done = true;
                            if self.data.settings.default_export_folder.trim().is_empty() {
                                if let Some(parent) = r.path.parent() {
                                    self.data.settings.default_export_folder =
                                        parent.to_string_lossy().into_owned();
                                }
                            }
                            self.save_store();
                            self.backups_stale = true;
                            self.pending_effects.push(Effect::CloseDialog("gate"));
                            self.toast(
                                ToastTone::Success,
                                crate::t!("app-initial-done"),
                                Some(crate::t!(
                                    "app-initial-done-desc",
                                    path = r.path.display().to_string()
                                )),
                            );
                        }
                        Err(e) => {
                            self.gate = Gate::Failed(e);
                            self.pending_effects.push(Effect::OpenDialog("gate"));
                        }
                    },
                    BackupKind::Manual => match result {
                        Ok(r) => {
                            if let Err(e) = platform::reveal_in_explorer(&r.path) {
                                self.toast(
                                    ToastTone::Danger,
                                    crate::t!("app-backup-reveal-failed"),
                                    Some(format!("{e:#}")),
                                );
                            }
                            self.backups_stale = true;
                            self.pending_effects.push(Effect::RefreshBackups);
                            self.toast(
                                ToastTone::Success,
                                crate::t!("app-backup-exported"),
                                Some(r.path.display().to_string()),
                            );
                        }
                        Err(e) => {
                            self.toast(ToastTone::Danger, crate::t!("app-backup-export-failed"), Some(e))
                        }
                    },
                    BackupKind::Auto => {
                        if let Err(e) = result {
                            self.toast(ToastTone::Danger, crate::t!("app-auto-backup-failed"), Some(e));
                        }
                    }
                },
                TaskDone::Backups { folder, result } => match result {
                    Ok(list) => {
                        let present: HashSet<&PathBuf> = list.iter().map(|b| &b.path).collect();
                        self.backup_selected.retain(|p| present.contains(p));
                        self.backups = Some((folder, list));
                        self.backups_error = None;
                        self.backups_stale = false;
                    }
                    Err(e) => {
                        self.backups = Some((folder, Vec::new()));
                        self.backups_error = Some(e);
                        self.backups_stale = false;
                    }
                },
                TaskDone::Cleanup { result } => match result {
                    Ok(c) => {
                        self.backups_stale = true;
                        if c.removed.is_empty() {
                            self.toast(ToastTone::Info, crate::t!("app-cleanup-none"), None);
                        } else {
                            let desc = if c.current_match_removed > 0 {
                                crate::t!(
                                    "app-cleanup-desc-current",
                                    groups = c.duplicate_groups,
                                    current = c.current_match_removed
                                )
                            } else {
                                crate::t!("app-cleanup-desc-groups", groups = c.duplicate_groups)
                            };
                            self.toast(
                                ToastTone::Success,
                                crate::t!("app-cleanup-done", count = c.removed.len()),
                                Some(desc),
                            );
                        }
                    }
                    Err(e) => self.toast(ToastTone::Danger, crate::t!("app-cleanup-failed"), Some(e)),
                },
                TaskDone::UpdateChecked { manual, result } => self.on_update_checked(manual, result),
                TaskDone::UpdateProgress(p) => self.on_update_progress(p),
                TaskDone::UpdateDownloaded { info, result } => {
                    self.on_update_downloaded(info, result)
                }
            }
        }
    }

    fn drain_effects(&mut self, ui: &mut Ui<'_>) {
        for e in std::mem::take(&mut self.pending_effects) {
            match e {
                Effect::OpenDialog(k) => ui.open_dialog(k),
                Effect::CloseDialog(k) => ui.close_dialog(k),
                Effect::ClearPathEdit(s, n) => {
                    self.path_edits.remove(&(s, n.clone()));
                    self.path_bases.remove(&(s, n));
                }
                Effect::ApplyTheme => {
                    self.applied_theme = None;
                    self.hex_input = self.data.settings.primary_color.clone();
                    self.font_input = self.data.settings.font_family.clone();
                }
                Effect::RefreshBackups => self.backups_stale = true,
            }
        }
    }

    fn apply_theme_if_needed(&mut self, ui: &mut Ui<'_>) {
        let key = (
            self.data.settings.theme,
            self.data.settings.primary_color.clone(),
            self.data.settings.language,
            self.data.settings.font_size,
        );
        if self.applied_theme.as_ref() == Some(&key) {
            return;
        }
        self.applied_theme = Some(key.clone());
        let rgb = crate::core::model::parse_color_u32(&key.1).unwrap_or(0x2563eb);
        let accent = Color::hex(rgb);
        let font_size = key.3 as f32;
        ui.set_themes(app_theme(false, accent, font_size), app_theme(true, accent, font_size));
        ui.set_locale(crate::i18n::locale_for_cpui(key.2));
        ui.set_appearance(match key.0 {
            ThemeMode::Light => Appearance::Light,
            ThemeMode::Dark => Appearance::Dark,
            ThemeMode::System => Appearance::System,
        });
    }

    fn drain_toasts(&mut self, ui: &mut Ui<'_>) {
        for m in std::mem::take(&mut self.toasts) {
            let el = ui.toast(&m.title);
            let el = match &m.desc {
                Some(d) => el.description(d),
                None => el,
            };
            match m.tone {
                ToastTone::Info => {
                    drop(el);
                }
                ToastTone::Success => {
                    drop(el.success().duration(std::time::Duration::from_millis(1500)));
                }
                ToastTone::Warning => {
                    drop(el.warning());
                }
                ToastTone::Danger => {
                    drop(el.danger());
                }
            }
        }
    }

    // ------------------------------------------------------------ 文件对话框 / 拖放

    fn handle_file_dialogs(&mut self, ui: &mut Ui<'_>) {
        if let Some(p) = ui.file_dialog_result("gate-folder").and_then(|s| s.first().cloned()) {
            if !p.is_dir() {
                self.toast(
                    ToastTone::Danger,
                    crate::t!("app-not-folder"),
                    Some(p.display().to_string()),
                );
            } else {
                self.pending_effects.push(Effect::CloseDialog("gate"));
                self.start_initial_backup(p);
            }
        }
        if let Some(p) = ui.file_dialog_result("export-folder").and_then(|s| s.first().cloned()) {
            if !p.is_dir() {
                self.toast(
                    ToastTone::Danger,
                    crate::t!("app-not-folder"),
                    Some(p.display().to_string()),
                );
            } else {
                self.data.settings.default_export_folder = p.to_string_lossy().into_owned();
                self.save_store();
                self.backups_stale = true;
                self.backup_page = 0;
                self.toast(
                    ToastTone::Success,
                    crate::t!("app-export-folder-updated"),
                    Some(p.display().to_string()),
                );
            }
        }
        if let Some(p) = ui.file_dialog_result("import-file").and_then(|s| s.first().cloned()) {
            self.begin_import(p);
        }
    }

    fn handle_dropped(&mut self, ui: &mut Ui<'_>) {
        if let Some(p) = ui.dropped_files().first().cloned() {
            if ui.window() == settings_window() {
                self.begin_import(p);
            } else {
                self.toast(
                    ToastTone::Info,
                    crate::t!("app-import-in-config"),
                    Some(p.display().to_string()),
                );
            }
        }
    }

    // ------------------------------------------------------------ 布局

    fn top_bar(&mut self, ui: &mut Ui<'_>, t: Theme) {
        let maximized = ui.window_maximized();
        let focus_search = ui.action(Cmd::Find);
        let refresh_key = ui.action(Cmd::Refresh);
        let new_var = ui.action(Cmd::NewVar);
        let mut add_group = false;
        let mut search_step: isize = 0;
        let mut minimize = false;
        let mut toggle_maximize = false;
        let mut close = false;
        ui.row()
            .w_fill()
            .min_h(44)
            .px(14)
            .gap(10)
            .items_center()
            .bg(t.surface)
            .border(1, t.border)
            .drag_window()
            .children(|ui| {
                let mut page = self.page;
                let changed = ui.segmented(&mut page).children(|g| {
                    g.item(Page::Env, crate::t!("app-nav-env")).icon(IconName::KeyValue);
                    g.item(Page::Path, crate::t!("app-nav-path")).icon(IconName::Folder);
                    g.item(Page::Groups, crate::t!("app-nav-groups")).icon(IconName::Layers);
                });
                if changed {
                    self.page = page;
                }
                ui.spacer();
                match self.page {
                    Page::Env | Page::Path => {
                        // 计数和箭头放在搜索框左侧，出现/隐藏时搜索框与窗口按钮位置不变
                        if !self.query.is_empty() {
                            let total = self.search_hits.len();
                            let cur = if total == 0 {
                                0
                            } else {
                                self.search_hit.min(total - 1) + 1
                            };
                            ui.text(format_args!("{cur}/{total}"))
                                .text_sm()
                                .muted()
                                .tabular_nums(true);
                            if ui
                                .button("")
                                .icon(IconName::ChevronUp)
                                .icon_only()
                                .ghost()
                                .small()
                                .disabled(total == 0)
                                .tooltip(crate::t!("app-search-prev"))
                                .clicked()
                            {
                                search_step = -1;
                            }
                            if ui
                                .button("")
                                .icon(IconName::ChevronDown)
                                .icon_only()
                                .ghost()
                                .small()
                                .disabled(total == 0)
                                .tooltip(crate::t!("app-search-next"))
                                .clicked()
                            {
                                search_step = 1;
                            }
                        }
                        let search = ui
                            .text_input(&mut self.query)
                            .placeholder(crate::t!("app-search-vars"))
                            .icon(IconName::Search)
                            .clearable()
                            .w(240)
                            .response();
                        if focus_search {
                            ui.focus(&search);
                        }
                        if search.focused() && ui.key_pressed(Key::Escape) {
                            self.query.clear();
                            ui.focus(&search);
                        } else if ui.key_pressed_on(&search, Key::Enter) {
                            search_step = if ui.input().shift { -1 } else { 1 };
                        }
                    }
                    Page::Groups => {
                        let search = ui
                            .text_input(&mut self.group_query)
                            .placeholder(crate::t!("app-search-groups"))
                            .icon(IconName::Search)
                            .clearable()
                            .w(240)
                            .response();
                        if focus_search {
                            ui.focus(&search);
                        }
                        if ui.button(crate::t!("app-add-group")).icon(IconName::Plus).clicked() {
                            add_group = true;
                        }
                    }
                }
                if ui
                    .button("")
                    .icon(IconName::Minus)
                    .icon_only()
                    .ghost()
                    .small()
                    .tab_stop(false)
                    .tooltip(crate::t!("app-minimize"))
                    .clicked()
                {
                    minimize = true;
                }
                if ui
                    .button("")
                    .icon(if maximized {
                        IconName::WindowRestore
                    } else {
                        IconName::WindowMaximize
                    })
                    .icon_only()
                    .ghost()
                    .small()
                    .tab_stop(false)
                    .maximize_button()
                    .tooltip(if maximized {
                        crate::t!("app-restore")
                    } else {
                        crate::t!("app-maximize")
                    })
                    .clicked()
                {
                    toggle_maximize = true;
                }
                if ui
                    .button("")
                    .icon(IconName::Close)
                    .icon_only()
                    .ghost()
                    .small()
                    .tab_stop(false)
                    .tooltip(crate::t!("app-close"))
                    .clicked()
                {
                    close = true;
                }
            });
        if refresh_key && matches!(self.page, Page::Env | Page::Path) {
            self.refresh();
        }
        if search_step != 0 {
            self.step_search(search_step);
        }
        if new_var && matches!(self.page, Page::Env | Page::Path) && self.gate == Gate::Done {
            self.open_new_editor(Scope::User);
        }
        if add_group {
            self.open_new_group();
        }
        if minimize {
            ui.minimize_window();
        }
        if toggle_maximize {
            ui.set_window_maximized(!maximized);
        }
        if close {
            ui.request_close();
        }
    }

    fn status_bar(&mut self, ui: &mut Ui<'_>, t: Theme) {
        let system = logic::merged_vars(&self.snap, &self.data, Scope::System).len();
        let user = logic::merged_vars(&self.snap, &self.data, Scope::User).len();
        let path_counts = |scope: Scope| -> usize {
            logic::merged_vars(&self.snap, &self.data, scope)
                .into_iter()
                .filter(|v| v.name.eq_ignore_ascii_case("path"))
                .map(|v| {
                    self.path_edits
                        .get(&(v.scope, v.name.clone()))
                        .map_or_else(|| crate::core::path_var::split_path_value(&v.value).len(), Vec::len)
                })
                .sum()
        };
        let sys_paths = path_counts(Scope::System);
        let usr_paths = path_counts(Scope::User);
        let mut check = false;
        let mut open_settings = false;
        ui.row()
            .w_fill()
            .h(26)
            .px(14)
            .gap(8)
            .items_center()
            .bg(t.muted)
            .border(1, t.border)
            .children(|ui| {
                if !self.is_admin {
                    let r = ui
                        .badge(crate::t!("app-non-admin"))
                        .warning()
                        .icon(IconName::Shield)
                        .response();
                    ui.tooltip(&r, crate::t!("app-non-admin-tip"));
                }
                if self.page == Page::Env {
                    ui.text(crate::t!(
                        "app-stat-vars",
                        total = system + user,
                        system = system,
                        user = user
                    ))
                    .text_sm()
                    .muted();
                }
                if self.page == Page::Path {
                    ui.text(crate::t!(
                        "app-stat-paths",
                        total = sys_paths + usr_paths,
                        system = sys_paths,
                        user = usr_paths
                    ))
                    .text_sm()
                    .muted();
                }
                if self.page == Page::Groups && !self.data.groups.is_empty() {
                    ui.text(crate::t!("app-stat-groups", count = self.data.groups.len()))
                        .text_sm()
                        .muted();
                }
                ui.spacer();
                if matches!(self.page, Page::Env | Page::Path)
                    && ui
                        .button(crate::t!("app-check-paths"))
                        .icon(IconName::FileSearch)
                        .small()
                        .clicked()
                {
                    check = true;
                }
                if self.page == Page::Env {
                    let mut lm = self.data.settings.layout_mode;
                    let changed = ui.segmented(&mut lm).small().children(|g| {
                        g.item(
                            crate::core::model::LayoutMode::Card,
                            crate::t!("app-layout-card"),
                        )
                        .icon(IconName::Modules);
                        g.item(
                            crate::core::model::LayoutMode::Table,
                            crate::t!("app-layout-table"),
                        )
                        .icon(IconName::Table);
                    });
                    if changed {
                        self.data.settings.layout_mode = lm;
                        self.save_store();
                    }
                }
                self.update_status_button(ui);
                ui.text(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .text_sm()
                    .muted();
                if ui
                    .button("")
                    .icon(IconName::Gear)
                    .icon_only()
                    .ghost()
                    .small()
                    .tab_stop(false)
                    .tooltip(crate::t!("config-title"))
                    .clicked()
                {
                    open_settings = true;
                }
            });
        if check {
            self.run_global_check();
        }
        if open_settings {
            let mut opts = cpui::Options::new(format!("rsenv - {}", crate::t!("config-title")))
                .size(900, 620)
                .min_size(480, 360)
                .centered()
                .resizable(true);
            opts = opts.parent(Window::MAIN);
            if let Some(logo) = &self.logo {
                opts = opts.icon(logo.clone());
            }
            ui.open_window(settings_window(), opts);
        }
    }

    fn gate_banner(&mut self, ui: &mut Ui<'_>) {
        match self.gate.clone() {
            Gate::Done => {}
            Gate::Pending | Gate::Running => {
                let t = ui.theme();
                ui.row()
                    .w_fill()
                    .p(10)
                    .gap(8)
                    .items_center()
                    .bg(t.accent.alpha(0.12))
                    .border(1, t.border)
                    .children(|ui| {
                        ui.spinner().size(16);
                        ui.text(crate::t!("app-gate-running"));
                    });
            }
            Gate::Failed(err) => {
                let mut retry = false;
                let mut choose = false;
                let t = ui.theme();
                ui.column()
                    .w_fill()
                    .p(10)
                    .gap(6)
                    .bg(t.danger.alpha(0.12))
                    .border(1, t.border)
                    .children(|ui| {
                        ui.alert(crate::t!("app-gate-alert"))
                            .title(crate::t!("app-gate-failed-title"))
                            .danger()
                            .icon(IconName::Shield);
                        ui.text(err.clone()).text_sm().muted();
                        ui.row().gap(8).children(|ui| {
                            if ui
                                .button(crate::t!("app-retry"))
                                .primary()
                                .icon(IconName::Refresh)
                                .clicked()
                            {
                                retry = true;
                            }
                            if ui
                                .button(crate::t!("app-choose-folder"))
                                .icon(IconName::FolderOpen)
                                .clicked()
                            {
                                choose = true;
                            }
                        });
                    });
                if retry {
                    let folder = backup::default_folder();
                    self.start_initial_backup(folder);
                }
                if choose {
                    ui.show_file_dialog(
                        "gate-folder",
                        cpui::FileDialog::open_folder().title(crate::t!("app-gate-choose-folder")),
                    );
                }
            }
        }
    }

    fn gate_dialog(&mut self, ui: &mut Ui<'_>) {
        let failed = matches!(self.gate, Gate::Failed(_));
        if !failed && !ui.is_dialog_open("gate") {
            return;
        }
        let err = match &self.gate {
            Gate::Failed(e) => e.clone(),
            _ => String::new(),
        };
        let mut retry = false;
        let mut choose = false;
        ui.dialog("gate")
            .title(crate::t!("app-gate-failed-title"))
            .children(|ui| {
                ui.text(crate::t!("app-gate-dialog-lead")).font_semibold();
                ui.text(crate::t!("app-gate-dialog-note")).muted().text_sm();
                ui.alert(&err).danger().icon(IconName::Error);
                ui.text(crate::t!(
                    "app-gate-last-folder",
                    path = self.gate_folder.display().to_string()
                ))
                .text_sm()
                .muted()
                .selectable();
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button(crate::t!("app-close")).clicked() {
                        ui.close_dialog("gate");
                    }
                    if ui
                        .button(crate::t!("app-choose-folder"))
                        .icon(IconName::FolderOpen)
                        .clicked()
                    {
                        choose = true;
                    }
                    if ui
                        .button(crate::t!("app-retry"))
                        .primary()
                        .icon(IconName::Refresh)
                        .clicked()
                    {
                        retry = true;
                    }
                });
            });
        if retry {
            let folder = backup::default_folder();
            ui.close_dialog("gate");
            self.start_initial_backup(folder);
        }
        if choose {
            ui.show_file_dialog(
                "gate-folder",
                cpui::FileDialog::open_folder().title(crate::t!("app-gate-choose-folder")),
            );
        }
    }
}

pub fn fmt_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// 自定义主题：拉开页面背景、卡片与边框的层次。
fn app_theme(dark: bool, accent: Color, font_size: f32) -> Theme {
    if dark {
        let mut t = Theme::dark();
        t.background = Color::hex(0x111114);
        t.surface = Color::hex(0x1c1c22);
        t.muted = Color::hex(0x24242b);
        t.border = Color::hex(0x34343e);
        t.border_strong = Color::hex(0x4c4c58);
        t.with_accent(accent).with_font_size(font_size)
    } else {
        let mut t = Theme::light();
        t.background = Color::hex(0xf3f4f6);
        t.surface = Color::hex(0xffffff);
        t.muted = Color::hex(0xe9ebef);
        t.border = Color::hex(0xd9dbe1);
        t.border_strong = Color::hex(0xb9bcc6);
        t.with_accent(accent).with_font_size(font_size)
    }
}

/// 设置独立窗口的标识。
pub(crate) fn settings_window() -> Window {
    Window::named("settings")
}

impl App for RsenvApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        self.tasks.set_waker(app.waker());
        self.process_tasks();
        if self.gate == Gate::Pending {
            let folder = backup::default_folder();
            self.start_initial_backup(folder);
        }
        if app.windows().is_empty() {
            self.finish_update_on_exit();
            app.quit();
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        crate::i18n::set_locale(self.data.settings.language);
        self.poll_auto_refresh(ui);
        self.poll_update(ui);
        self.sample_window_state(ui);
        self.process_tasks();
        self.drain_effects(ui);
        self.apply_theme_if_needed(ui);
        self.handle_file_dialogs(ui);
        self.handle_dropped(ui);
        ui.set_toast_position(ToastPosition::BottomRight);
        if self.gate == Gate::Pending {
            let folder = backup::default_folder();
            self.start_initial_backup(folder);
        }
        if ui.window() == settings_window() {
            self.settings_ui(ui);
            self.config_dialogs(ui);
            self.drain_toasts(ui);
            return;
        }
        self.sync_search();
        let t = ui.theme();
        ui.column().fill().children(|ui| {
            self.top_bar(ui, t);
            self.gate_banner(ui);
            match self.page {
                Page::Env => self.env_page(ui),
                Page::Path => self.path_page(ui),
                Page::Groups => self.groups_page(ui),
            }
            self.status_bar(ui, t);
        });
        self.gate_dialog(ui);
        self.home_dialogs(ui);
        self.groups_dialogs(ui);
        if !ui.is_window_open(settings_window()) {
            self.drain_toasts(ui);
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        self.save_store();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_app(page: Page) -> RsenvApp {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let mut app = RsenvApp::new();
        let path = std::env::temp_dir()
            .join("rsenv-app-tests")
            .join(format!("data-{}-{}.json", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        app.store = Store::at(path);
        app.gate = Gate::Done;
        app.page = page;
        let mut d = AppData::default();
        d.ui.panels = crate::core::store::default_panels();
        d.groups.push(crate::core::model::Group {
            id: "g1".into(),
            name: "测试组".into(),
            scope: Scope::User,
            variables: vec!["JAVA_HOME".into(), "PATH".into()],
            schemes: vec![crate::core::model::Scheme {
                id: "s1".into(),
                name: "方案一".into(),
                values: [("JAVA_HOME".to_string(), "C:\\jdk".to_string())].into_iter().collect(),
            }],
            active_scheme_id: Some("s1".into()),
        });
        d.settings.sensitive_keywords.push("token".into());
        app.data = d;
        app.query = String::new();
        app
    }

    #[test]
    fn renders_all_pages() {
        for page in [Page::Env, Page::Path, Page::Groups] {
            let mut app = test_app(page);
            cpui::doctest::run(app);
            app = test_app(page);
            app.query = "path".into();
            cpui::doctest::run(app);
            let mut app = test_app(page);
            app.data.settings.layout_mode = crate::core::model::LayoutMode::Table;
            cpui::doctest::run(app);
        }
        for tab in crate::core::store::SettingsTab::ALL {
            let mut app = test_app(Page::Env);
            app.data.ui.settings_tab = tab;
            cpui::doctest::show(move |ui| app.settings_ui(ui));
        }
    }

    #[test]
    fn search_hits_and_navigation() {
        use crate::core::registry::RegVar;
        let rv = |n: &str, v: &str| RegVar { name: n.into(), value: v.into(), expand: false };
        let mut app = test_app(Page::Env);
        app.data.settings.sensitive_fields_enabled = true;
        app.snap = Snapshot {
            system: vec![rv("PATH", r"D:\sys"), rv("JAVA_HOME", r"C:\jdk")],
            user: vec![
                rv("NPM_CONFIG", "pnpm"),
                rv("API_TOKEN", "abcdefgh-secret"),
                rv("Path", r"C:\a;C:\pnpm;C:\b"),
            ],
            ..Default::default()
        };
        app.query = "pnpm".into();
        app.sync_search();
        assert_eq!(
            app.search_hits,
            vec![SearchHit::Var { scope: Scope::User, name: "NPM_CONFIG".into() }]
        );
        assert_eq!(
            app.search_pending_scroll,
            Some(SearchHit::Var { scope: Scope::User, name: "NPM_CONFIG".into() })
        );

        // 遮挡的敏感值不参与匹配，展开后才匹配完整值
        app.query = "secret".into();
        app.sync_search();
        assert!(app.search_hits.is_empty());
        app.show_full.insert((Scope::User, "API_TOKEN".into()));
        app.sync_search();
        assert_eq!(app.search_hits.len(), 1);

        // Path 页：每个匹配的路径项算一跳，循环导航
        app.page = Page::Path;
        app.query = "c:".into();
        app.sync_search();
        let hits: Vec<_> = app.search_hits.clone();
        assert!(hits.iter().all(|h| matches!(h, SearchHit::PathItem { scope: Scope::User, index: _, .. })));
        assert_eq!(hits.len(), 3);
        app.search_hit = 0;
        app.step_search(-1);
        assert_eq!(app.search_hit, 2);
        app.step_search(1);
        assert_eq!(app.search_hit, 0);

        app.query.clear();
        app.sync_search();
        assert!(app.search_hits.is_empty());
    }

    #[test]
    fn renders_update_states() {
        use crate::core::updater::UpdateInfo;
        let info = UpdateInfo {
            version: "9.9.9".into(),
            url: "https://example.invalid/setup.exe".into(),
            size: 100,
            sha256: "0".repeat(64),
            page_url: "https://example.invalid/release".into(),
        };
        let phases = [
            UpdatePhase::Idle,
            UpdatePhase::Checking,
            UpdatePhase::Latest,
            UpdatePhase::Found(info.clone()),
            UpdatePhase::Downloading { info: info.clone(), percent: 42 },
            UpdatePhase::Ready { info: info.clone(), path: std::env::temp_dir().join("x.exe") },
            UpdatePhase::CheckFailed("network down".into()),
            UpdatePhase::DownloadFailed { info: info.clone(), error: "bad hash".into() },
        ];
        for phase in phases {
            for installed in [None, Some(PathBuf::from(r"C:\rsenv\rsenv.exe"))] {
                for page in [Page::Env, Page::Path, Page::Groups] {
                    let mut app = test_app(page);
                    app.installed_exe = installed.clone();
                    app.update = phase.clone();
                    app.data.ui.last_update_check = 1_700_000_000;
                    assert_eq!(app.has_status_button(), !matches!(
                        phase,
                        UpdatePhase::Idle
                            | UpdatePhase::Checking
                            | UpdatePhase::Latest
                            | UpdatePhase::CheckFailed(_)
                    ));
                    cpui::doctest::run(app);
                }
            }
        }
    }

    #[test]
    fn exit_resets_incomplete_update_check() {
        use crate::core::updater::UpdateInfo;
        let info = UpdateInfo {
            version: "9.9.9".into(),
            url: String::new(),
            size: 1,
            sha256: "0".repeat(64),
            page_url: String::new(),
        };
        for phase in [
            UpdatePhase::Checking,
            UpdatePhase::Found(info.clone()),
            UpdatePhase::Downloading { info: info.clone(), percent: 10 },
            UpdatePhase::DownloadFailed { info, error: "x".into() },
        ] {
            let mut app = test_app(Page::Env);
            app.data.ui.last_update_check = 123;
            app.update = phase;
            app.finish_update_on_exit();
            assert_eq!(app.data.ui.last_update_check, 0);
        }
        let mut app = test_app(Page::Env);
        app.data.ui.last_update_check = 123;
        app.update = UpdatePhase::Latest;
        app.finish_update_on_exit();
        assert_eq!(app.data.ui.last_update_check, 123);
    }

    #[test]
    fn renders_dialogs() {
        // 变量编辑抽屉
        let mut app = test_app(Page::Env);
        app.open_editor_for_test();
        cpui::doctest::run(app);
        // 全局路径检测
        let mut app = test_app(Page::Path);
        app.snap.user.push(crate::core::registry::RegVar {
            name: "BAD_DIR".into(),
            value: r"C:\rsenv-not-exist-xyz".into(),
            expand: false,
        });
        app.snap.system.push(crate::core::registry::RegVar {
            name: "Path".into(),
            value: r"C:\rsenv-not-exist-xyz;C:\Windows".into(),
            expand: false,
        });
        app.run_global_check_for_test();
        cpui::doctest::run(app);
        // 变量组与方案抽屉
        let mut app = test_app(Page::Groups);
        app.open_group_sheet_for_test();
        cpui::doctest::run(app);
        let mut app = test_app(Page::Groups);
        app.open_scheme_sheet_for_test();
        cpui::doctest::run(app);
        // 导入抽屉（使用临时备份内容）
        let mut app = test_app(Page::Env);
        let p = std::env::temp_dir().join(format!("rsenv-test-import-{}.json", std::process::id()));
        let cfg = backup::with_export_time(backup::build_config(&app.data, &app.snap));
        backup::write_json(&p, &cfg).unwrap();
        app.begin_import(p.clone());
        cpui::doctest::show(move |ui| {
            app.settings_ui(ui);
            app.config_dialogs(ui);
        });
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
impl RsenvApp {
    fn open_editor_for_test(&mut self) {
        let snap = self.snap.clone();
        if let Some(v) = logic::merged_vars(&snap, &self.data, Scope::User).into_iter().next() {
            self.open_editor(&v);
        } else {
            self.open_new_editor(Scope::User);
        }
    }
    fn run_global_check_for_test(&mut self) {
        self.run_global_check();
    }
    fn open_group_sheet_for_test(&mut self) {
        let g = self.data.groups[0].clone();
        self.open_edit_group(&g);
    }
    fn open_scheme_sheet_for_test(&mut self) {
        let g = self.data.groups[0].clone();
        let s = g.schemes[0].clone();
        self.open_edit_scheme(&g, &s);
    }
}
