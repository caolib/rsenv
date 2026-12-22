//! 主页：环境变量面板、Path 编辑、变量编辑抽屉、路径检测与差异。

use std::collections::HashSet;
use std::path::Path;

use cpui::{IconName, Side, TableColumn, Ui};

use crate::app::logic::{self, CheckItem, GlobalCheck, PathCache, VarView, join_path_items};
use crate::app::ops::{Change, Effect};
use crate::app::{Cmd, Gate, RsenvApp, ToastTone};
use crate::core::diff::{PathDiffRow, PathStatus, diff_paths};
use crate::core::env::Snapshot;
use crate::core::model::{AltValue, DisabledVar, EnvOp, LayoutMode, Scope, now_ms};
use crate::core::path_var::{PathKind, is_path_like, is_path_list_var, is_url, split_path_value};
use crate::core::registry::validate_name;
use crate::core::store::AppData;
use crate::platform;

#[derive(Clone, Debug)]
pub struct VarEditor {
    pub original: Option<String>,
    pub scope: Scope,
    pub name: String,
    pub value: String,
    pub enabled: bool,
    pub kv: String,
    pub alt_value: String,
    pub alt_note: String,
    pub editing_note: Option<(String, String)>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MissingItem {
    pub index: usize,
    pub path: String,
    pub selected: bool,
}

pub struct PathCheckState {
    pub scope: Scope,
    pub name: String,
    pub dup_removed: usize,
    pub missing: Vec<MissingItem>,
}

pub struct PathDiffState {
    pub scope: Scope,
    pub name: String,
    pub disabled: bool,
    pub rows: Vec<PathDiffRow>,
    pub new_items: Vec<String>,
    pub added: usize,
    pub removed: usize,
}

pub struct GlobalCheckState {
    pub check: GlobalCheck,
}

#[derive(Clone, Copy, Debug)]
enum CardAct {
    ToggleShow,
    CopyValue,
    CopyName,
    Open,
    Edit,
    Delete,
}

enum PathRowAct {
    Open(usize),
    Insert(usize),
    Delete(usize),
}

enum AltAct {
    Add,
    Apply(usize),
    Delete(usize),
    EditNote(usize),
    SaveNote,
    CancelNote,
}

impl RsenvApp {
    pub(crate) fn env_page(&mut self, ui: &mut Ui<'_>) {
        self.variables_page(ui, false);
    }

    pub(crate) fn path_page(&mut self, ui: &mut Ui<'_>) {
        self.variables_page(ui, true);
    }

    fn variables_page(&mut self, ui: &mut Ui<'_>, path: bool) {
        ui.scroll().fill().p(20).children(|ui| {
            ui.column().w_fill().gap(12).children(|ui| {
                self.home_toolbar(ui, !path);
                if let Some(err) = self.snap_err.clone() {
                    ui.alert(&err).danger().title("读取环境变量失败").icon(IconName::Error);
                }
                let snap = self.snap.clone();
                let data = self.data.clone();
                if path {
                    self.path_panel(ui, &snap, Scope::System);
                    self.path_panel(ui, &snap, Scope::User);
                } else {
                    self.normal_panel(ui, &snap, &data, Scope::System);
                    self.normal_panel(ui, &snap, &data, Scope::User);
                }
            });
        });
    }

    fn home_toolbar(&mut self, ui: &mut Ui<'_>, show_layout: bool) {
        let mut refresh = false;
        let mut check = false;
        let focus_search = ui.action(Cmd::Find);
        let new_var = ui.action(Cmd::NewVar);
        let refresh_key = ui.action(Cmd::Refresh);
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let search = ui
                .text_input(&mut self.query)
                .placeholder("搜索变量名或值")
                .icon(IconName::Search)
                .clearable()
                .w(240)
                .response();
            if focus_search {
                ui.focus(&search);
            }
            ui.spacer();
            if ui.button("刷新").icon(IconName::Refresh).clicked() {
                refresh = true;
            }
            if ui.button("路径检测").icon(IconName::FileSearch).clicked() {
                check = true;
            }
            if show_layout {
                let mut lm = self.data.settings.layout_mode;
                let changed = ui.segmented(&mut lm).small().children(|g| {
                    g.item(LayoutMode::Card, "卡片").icon(IconName::Modules);
                    g.item(LayoutMode::Table, "表格").icon(IconName::Table);
                });
                if changed {
                    self.data.settings.layout_mode = lm;
                    self.save_store();
                }
            }
        });
        if refresh || refresh_key {
            self.refresh();
        }
        if check {
            self.run_global_check();
        }
        if new_var && self.gate == Gate::Done {
            self.open_new_editor(Scope::User);
        }
    }

    pub fn toggle_panel(&mut self, key: &str) {
        let p = &mut self.data.ui.panels;
        if let Some(i) = p.iter().position(|k| k == key) {
            p.remove(i);
        } else {
            p.push(key.to_string());
        }
        self.save_store();
    }

    pub(crate) fn run_global_check(&mut self) {
        let snap = &self.snap;
        let cache = &self.path_cache;
        let check = logic::global_check(snap, |raw| cache.kind(snap, raw));
        self.global_check = Some(GlobalCheckState { check });
        self.pending_effects.push(Effect::OpenDialog("global-check"));
    }

    // ------------------------------------------------------------ Path 面板

    fn path_panel(&mut self, ui: &mut Ui<'_>, snap: &Snapshot, scope: Scope) {
        let key = match scope {
            Scope::System => "system-path",
            Scope::User => "user-path",
        };
        let q = self.query.clone();
        let vars: Vec<VarView> = logic::merged_vars(snap, &self.data, scope)
            .into_iter()
            .filter(|v| v.name.eq_ignore_ascii_case("path") && logic::matches(v, &q))
            .collect();
        let expanded = self.data.ui.panels.iter().any(|k| k == key);
        let t = ui.theme();
        let mut toggle = false;
        let mut add = false;
        ui.column()
            .w_fill()
            .gap(8)
            .p(12)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .children(|ui| {
                let ((), head) = ui
                    .row()
                    .w_fill()
                    .gap(8)
                    .items_center()
                    .rounded(t.radius)
                    .hover(|s| s.bg(t.accent.alpha(0.06)))
                    .children_with_response(|ui| {
                        if ui
                            .button("")
                            .icon(if expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(if expanded { "折叠" } else { "展开" })
                            .clicked()
                        {
                            toggle = true;
                        }
                        ui.text(format!("{} Path 变量", scope.label())).font_semibold();
                        ui.badge(format!("{} 项", vars.len()));
                        ui.spacer();
                        if vars.len() != 1
                            && ui.button("添加路径").icon(IconName::Plus).small().clicked()
                        {
                            add = true;
                        }
                    });
                if (toggle || head.clicked()) && !add {
                    self.toggle_panel(key);
                }
                let open_now = self.data.ui.panels.iter().any(|k| k == key) || !q.is_empty();
                ui.reveal(("path-body", scope), open_now).children(|ui, _shown| {
                    if vars.is_empty() {
                        let msg = if q.is_empty() {
                            format!("未找到{} Path 变量", scope.label())
                        } else {
                            "未找到匹配的 Path 变量".to_string()
                        };
                        ui.text(msg).muted().text_sm();
                    } else {
                        let flat = vars.len() == 1;
                        ui.column().w_fill().gap(8).children(|ui| {
                            for v in &vars {
                                ui.key((scope, &v.name), |ui| {
                                    self.path_var_block(ui, snap, v, flat);
                                });
                            }
                        });
                    }
                });
            });
        if add {
            self.add_path_item(scope, &vars);
        }
    }

    fn add_path_item(&mut self, scope: Scope, vars: &[VarView]) {
        let Some(v) = vars
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case("path"))
            .or_else(|| vars.first())
        else {
            self.open_new_editor(scope);
            return;
        };
        let key = (scope, v.name.clone());
        let items = self
            .path_edits
            .entry(key.clone())
            .or_insert_with(|| split_path_value(&v.value));
        items.push(String::new());
        self.path_open.insert(key, true);
    }

    fn path_var_block(&mut self, ui: &mut Ui<'_>, snap: &Snapshot, v: &VarView, flat: bool) {
        let t = ui.theme();
        let scope = v.scope;
        let key = (scope, v.name.clone());
        let original = v.value.clone();
        {
            let items = self
                .path_edits
                .entry(key.clone())
                .or_insert_with(|| split_path_value(&original));
            if !logic::path_dirty(items, &original) {
                let fresh = split_path_value(&original);
                if *items != fresh {
                    *items = fresh;
                }
            }
        }
        let dirty = self
            .path_edits
            .get(&key)
            .is_some_and(|it| logic::path_dirty(it, &original));
        let len = self.path_edits.get(&key).map_or(0, Vec::len);
        let open = *self
            .path_open
            .entry(key.clone())
            .or_insert_with(|| v.name.eq_ignore_ascii_case("path"));
        if flat {
            let mut add = false;
            let mut save = false;
            let mut cancel = false;
            let mut diff = false;
            let mut check = false;
            ui.column().w_fill().gap(6).children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.spacer();
                    if ui
                        .button("路径检测")
                        .icon(IconName::FileSearch)
                        .small()
                        .clicked()
                    {
                        check = true;
                    }
                    if ui.button("添加路径").icon(IconName::Plus).small().clicked() {
                        add = true;
                    }
                    if dirty {
                        if ui.button("差异").icon(IconName::FileDiff).small().clicked() {
                            diff = true;
                        }
                        if ui.button("取消").icon(IconName::Undo).small().clicked() {
                            cancel = true;
                        }
                        if ui.button("保存").icon(IconName::Save).primary().small().clicked() {
                            save = true;
                        }
                    }
                });
                if add {
                    if let Some(items) = self.path_edits.get_mut(&key) {
                        items.push(String::new());
                    }
                }
                self.path_var_body(ui, snap, &key);
            });
            if save {
                self.save_path_var(scope, &v.name);
            }
            if cancel {
                self.path_edits.remove(&key);
            }
            if diff {
                self.open_path_diff(scope, &v.name, &original, v.disabled);
            }
            if check {
                self.check_path_var(scope, &v.name);
            }
            return;
        }
        let mut toggle_open = false;
        let mut add = false;
        let mut save = false;
        let mut cancel = false;
        let mut diff = false;
        let mut check = false;
        let base = ui.column().w_fill().gap(6);
        let block = if flat {
            base
        } else {
            base.p(10)
                .bg(t.background)
                .border(1, if dirty { t.warning } else { t.border })
                .rounded(t.radius)
        };
        block
            .children(|ui| {
                let ((), head) = ui
                    .row()
                    .w_fill()
                    .gap(8)
                    .items_center()
                    .rounded(t.radius)
                    .hover(|s| s.bg(t.accent.alpha(0.06)))
                    .children_with_response(|ui| {
                        if ui
                            .button("")
                            .icon(if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(if open { "折叠" } else { "展开" })
                            .clicked()
                        {
                            toggle_open = true;
                        }
                        if dirty {
                            ui.text(&v.name).font_semibold().mono().text_color(t.warning);
                        } else {
                            ui.text(&v.name).font_semibold().mono();
                        }
                        ui.badge(format!("{} 项", len));
                        if v.disabled {
                            ui.badge("已禁用").warning();
                        }
                        if dirty {
                            ui.badge("已修改").warning();
                        }
                        ui.spacer();
                        if ui
                            .button("路径检测")
                            .icon(IconName::FileSearch)
                            .small()
                            .clicked()
                        {
                            check = true;
                        }
                        if ui.button("添加路径").icon(IconName::Plus).small().clicked() {
                            add = true;
                        }
                        if dirty {
                            if ui.button("差异").icon(IconName::FileDiff).small().clicked() {
                                diff = true;
                            }
                            if ui.button("取消").icon(IconName::Undo).small().clicked() {
                                cancel = true;
                            }
                            if ui.button("保存").icon(IconName::Save).primary().small().clicked() {
                                save = true;
                            }
                        }
                    });
                if (toggle_open || head.clicked()) && !(add || save || cancel || diff || check) {
                    let cur = *self.path_open.get(&key).unwrap_or(&false);
                    self.path_open.insert(key.clone(), !cur);
                }
                if add {
                    let items = self
                        .path_edits
                        .entry(key.clone())
                        .or_insert_with(|| split_path_value(&original));
                    items.push(String::new());
                    self.path_open.insert(key.clone(), true);
                }
                let open_now = *self.path_open.get(&key).unwrap_or(&false);
                ui.reveal(("pv", scope, &v.name), open_now)
                    .children(|ui, _shown| {
                        self.path_var_body(ui, snap, &key);
                    });
            });
        if save {
            self.save_path_var(scope, &v.name);
        }
        if cancel {
            self.path_edits.remove(&key);
        }
        if diff {
            self.open_path_diff(scope, &v.name, &original, v.disabled);
        }
        if check {
            self.check_path_var(scope, &v.name);
        }
    }

    fn path_var_body(&mut self, ui: &mut Ui<'_>, snap: &Snapshot, key: &(Scope, String)) {
        let t = ui.theme();
        let n = self.path_edits.get(key).map_or(0, Vec::len);
        if n == 0 {
            ui.text("路径列表为空，请点击「添加路径」").muted().text_sm();
            return;
        }
        let mut acts: Vec<PathRowAct> = Vec::new();
        if let Some(items) = self.path_edits.get_mut(key) {
            let cache = &self.path_cache;
            ui.list(n)
                .row_height(42)
                .h(((n as f32) * 42.0 + 4.0).min(440.0))
                .bordered()
                .rounded_md()
                .show(|ui, i| {
                    ui.row().w_fill().h_fill().gap(6).px(8).items_center().children(|ui| {
                        let raw = items[i].clone();
                        let kind = if raw.trim().is_empty() {
                            PathKind::Missing
                        } else {
                            cache.kind(snap, &raw)
                        };
                        match kind {
                            PathKind::Missing => {
                                ui.icon(IconName::Error).size(16).text_color(t.danger);
                            }
                            PathKind::File | PathKind::Dir => {
                                ui.icon(IconName::Success).size(16).text_color(t.success);
                            }
                        }
                        ui.text_input(&mut items[i])
                            .mono()
                            .small()
                            .placeholder("输入路径");
                        if ui
                            .button("")
                            .icon(IconName::FolderOpen)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip("打开目录")
                            .disabled(kind == PathKind::Missing)
                            .clicked()
                        {
                            acts.push(PathRowAct::Open(i));
                        }
                        if ui
                            .button("")
                            .icon(IconName::Plus)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip("在下方插入路径")
                            .clicked()
                        {
                            acts.push(PathRowAct::Insert(i));
                        }
                        if ui
                            .button("")
                            .icon(IconName::Trash)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip("删除路径")
                            .clicked()
                        {
                            acts.push(PathRowAct::Delete(i));
                        }
                    });
                });
        }
        for a in acts {
            match a {
                PathRowAct::Open(i) => {
                    let raw = self
                        .path_edits
                        .get(key)
                        .and_then(|v| v.get(i))
                        .cloned()
                        .unwrap_or_default();
                    let expanded = PathCache::expand(snap, &raw);
                    if let Err(e) = platform::open_path(Path::new(&expanded)) {
                        self.toast(ToastTone::Danger, "打开失败", Some(format!("{e:#}")));
                    }
                }
                PathRowAct::Insert(i) => {
                    if let Some(v) = self.path_edits.get_mut(key) {
                        let at = (i + 1).min(v.len());
                        v.insert(at, String::new());
                    }
                }
                PathRowAct::Delete(i) => {
                    if let Some(v) = self.path_edits.get_mut(key) {
                        if i < v.len() {
                            v.remove(i);
                        }
                    }
                }
            }
        }
    }

    fn check_path_var(&mut self, scope: Scope, name: &str) {
        let key = (scope, name.to_string());
        let dup: usize;
        let missing: Vec<MissingItem>;
        {
            let Some(items) = self.path_edits.get_mut(&key) else {
                return;
            };
            let mut seen = HashSet::new();
            let mut deduped = Vec::with_capacity(items.len());
            let mut removed = 0usize;
            for it in items.iter() {
                let norm = it.trim().to_lowercase();
                if norm.is_empty() {
                    deduped.push(it.clone());
                } else if seen.insert(norm) {
                    deduped.push(it.trim().to_string());
                } else {
                    removed += 1;
                }
            }
            dup = removed;
            *items = deduped;
            let snap = &self.snap;
            let cache = &self.path_cache;
            missing = items
                .iter()
                .enumerate()
                .filter(|(_, s)| is_path_like(s) && cache.kind(snap, s) == PathKind::Missing)
                .map(|(i, s)| MissingItem {
                    index: i,
                    path: s.clone(),
                    selected: true,
                })
                .collect();
        }
        if missing.is_empty() {
            if dup > 0 {
                self.toast(
                    ToastTone::Success,
                    format!("检测完成，已删除 {dup} 个重复路径，未发现不存在路径"),
                    None,
                );
            } else {
                self.toast(ToastTone::Success, "检测完成，未发现重复或不存在的路径", None);
            }
        } else {
            self.path_check = Some(PathCheckState {
                scope,
                name: name.to_string(),
                dup_removed: dup,
                missing,
            });
            self.pending_effects.push(Effect::OpenDialog("path-check"));
        }
    }

    fn open_path_diff(&mut self, scope: Scope, name: &str, original: &str, disabled: bool) {
        let key = (scope, name.to_string());
        let Some(items) = self.path_edits.get(&key) else {
            return;
        };
        let old_items = split_path_value(original);
        let new_items: Vec<String> = items
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let rows = diff_paths(&old_items, &new_items);
        let added = rows.iter().filter(|r| r.status == PathStatus::Added).count();
        let removed = rows.iter().filter(|r| r.status == PathStatus::Removed).count();
        self.path_diff = Some(PathDiffState {
            scope,
            name: name.to_string(),
            disabled,
            rows,
            new_items,
            added,
            removed,
        });
        self.pending_effects.push(Effect::OpenDialog("path-diff"));
    }

    fn save_path_var(&mut self, scope: Scope, name: &str) {
        let key = (scope, name.to_string());
        let Some(items) = self.path_edits.get(&key).cloned() else {
            return;
        };
        let joined = join_path_items(&items);
        if joined.is_empty() {
            self.toast(ToastTone::Warning, "路径列表为空，已取消保存", None);
            return;
        }
        let disabled = self
            .data
            .disabled
            .get(scope)
            .keys()
            .any(|k| k.eq_ignore_ascii_case(name));
        self.submit_path_value(scope, name, disabled, joined, true);
    }

    fn submit_path_value(
        &mut self,
        scope: Scope,
        name: &str,
        disabled: bool,
        value: String,
        clear_edit: bool,
    ) -> bool {
        let name = name.to_string();
        let suffix = if disabled { "（已禁用）" } else { "" };
        let msg = format!("变量 \"{name}\" 更新成功{suffix}");
        let mut change = Change::new(msg);
        if disabled {
            let n = name.clone();
            let val = value.clone();
            change = change.update(move |d| {
                d.disabled.get_mut(scope).insert(
                    n.clone(),
                    DisabledVar {
                        value: val,
                        disabled_at: now_ms(),
                    },
                );
            });
        } else {
            change = change.ops(scope, vec![EnvOp::set(name.clone(), value)]);
        }
        if clear_edit {
            change = change.effect(Effect::ClearPathEdit(scope, name));
        }
        self.submit(change)
    }

    // ------------------------------------------------------------ 普通变量面板

    fn normal_panel(&mut self, ui: &mut Ui<'_>, snap: &Snapshot, data: &AppData, scope: Scope) {
        let key = match scope {
            Scope::System => "system",
            Scope::User => "user",
        };
        let q = self.query.clone();
        let vars: Vec<VarView> = logic::merged_vars(snap, data, scope)
            .into_iter()
            .filter(|v| !v.name.eq_ignore_ascii_case("path") && logic::matches(v, &q))
            .collect();
        let expanded = data.ui.panels.iter().any(|k| k == key);
        let t = ui.theme();
        let mut toggle = false;
        let mut add = false;
        ui.column()
            .w_fill()
            .gap(8)
            .p(12)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .children(|ui| {
                let ((), head) = ui
                    .row()
                    .w_fill()
                    .gap(8)
                    .items_center()
                    .rounded(t.radius)
                    .hover(|s| s.bg(t.accent.alpha(0.06)))
                    .children_with_response(|ui| {
                        if ui
                            .button("")
                            .icon(if expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(if expanded { "折叠" } else { "展开" })
                            .clicked()
                        {
                            toggle = true;
                        }
                        ui.text(format!("{}环境变量", scope.label())).font_semibold();
                        ui.badge(format!("{} 项", vars.len()));
                        ui.spacer();
                        if ui.button("添加").icon(IconName::Plus).small().clicked() {
                            add = true;
                        }
                    });
                if (toggle || head.clicked()) && !add {
                    self.toggle_panel(key);
                }
                let open_now = self.data.ui.panels.iter().any(|k| k == key) || !q.is_empty();
                ui.reveal(("normal-body", scope), open_now).children(|ui, _shown| {
                    if vars.is_empty() {
                        let msg = if q.is_empty() {
                            format!("暂无{}环境变量", scope.label())
                        } else {
                            "未找到匹配的环境变量".to_string()
                        };
                        ui.text(msg).muted().text_sm();
                    } else if self.data.settings.layout_mode == LayoutMode::Card {
                        ui.grid(280).w_fill().gap(10).children(|ui| {
                            for v in &vars {
                                ui.key((scope, &v.name), |ui| {
                                    self.var_card(ui, v);
                                });
                            }
                        });
                    } else {
                        self.var_table(ui, &vars);
                    }
                });
            });
        if add {
            self.open_new_editor(scope);
        }
    }

    fn var_table(&mut self, ui: &mut Ui<'_>, vars: &[VarView]) {
        let cols = [
            TableColumn::new("名称").w(240),
            TableColumn::new("值"),
            TableColumn::new("操作").w(140),
        ];
        let h = ((vars.len() + 1) as f32 * 34.0 + 24.0).min(560.0);
        let settings = self.data.settings.clone();
        let show_full = self.show_full.clone();
        let mut acts: Vec<(usize, CardAct)> = Vec::new();
        ui.table(&cols, vars.len())
            .row_height(34)
            .h(h)
            .show(|row, i| {
                let v = &vars[i];
                row.text(&v.name).mono();
                let sensitive = settings.is_sensitive(&v.name);
                let shown = show_full.contains(&(v.scope, v.name.clone()));
                let display = if sensitive && !shown {
                    logic::mask_value(&v.value)
                } else {
                    v.value.clone()
                };
                row.text(display).mono().truncate();
                row.cell(|ui| {
                    ui.row().gap(2).children(|ui| {
                        if ui
                            .button("")
                            .icon(IconName::Copy)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip("复制值")
                            .clicked()
                        {
                            acts.push((i, CardAct::CopyValue));
                        }
                        if ui
                            .button("")
                            .icon(IconName::Edit)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip("编辑")
                            .clicked()
                        {
                            acts.push((i, CardAct::Edit));
                        }
                        if ui
                            .button("")
                            .icon(IconName::Trash)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip("删除")
                            .clicked()
                        {
                            acts.push((i, CardAct::Delete));
                        }
                    });
                });
            });
        for (i, a) in acts {
            if let Some(v) = vars.get(i) {
                self.handle_card_act(ui, a, v);
            }
        }
    }

    fn var_card(&mut self, ui: &mut Ui<'_>, v: &VarView) {
        let t = ui.theme();
        let sensitive = self.data.settings.is_sensitive(&v.name);
        let shown = self.show_full.contains(&(v.scope, v.name.clone()));
        let masked = sensitive && !shown;
        let display = if masked {
            logic::mask_value(&v.value)
        } else {
            v.value.clone()
        };
        let mut acts: Vec<CardAct> = Vec::new();
        let ((), resp) = ui
            .column()
            .w_fill()
            .p(12)
            .gap(6)
            .bg(t.background)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .opacity(if v.disabled { 0.7 } else { 1.0 })
            .children_with_response(|ui| {
                ui.row().w_fill().gap(4).items_center().children(|ui| {
                    ui.text(&v.name).font_semibold().truncate().w_fill();
                    if v.disabled {
                        ui.badge("已禁用").warning();
                    }
                    if sensitive {
                        let tip = if shown { "隐藏完整值" } else { "显示完整值" };
                        if ui
                            .button("")
                            .icon(if shown { IconName::EyeOff } else { IconName::Eye })
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tip)
                            .clicked()
                        {
                            acts.push(CardAct::ToggleShow);
                        }
                    }
                    if ui
                        .button("")
                        .icon(IconName::Copy)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip("复制值")
                        .clicked()
                    {
                        acts.push(CardAct::CopyValue);
                    }
                    if ui
                        .button("")
                        .icon(IconName::Edit)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip("编辑")
                        .clicked()
                    {
                        acts.push(CardAct::Edit);
                    }
                    let more = ui
                        .button("")
                        .icon(IconName::More)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip("更多")
                        .response();
                    ui.dropdown_menu(&more).children(|ui| {
                        if ui.menu_item("复制值").icon(IconName::Copy).clicked() {
                            acts.push(CardAct::CopyValue);
                        }
                        if ui.menu_item("复制名称").clicked() {
                            acts.push(CardAct::CopyName);
                        }
                        if is_url(&v.value) {
                            if ui.menu_item("在浏览器中打开").icon(IconName::Globe).clicked() {
                                acts.push(CardAct::Open);
                            }
                        } else if is_path_like(&v.value) {
                            if ui.menu_item("打开").icon(IconName::FolderOpen).clicked() {
                                acts.push(CardAct::Open);
                            }
                        }
                        ui.menu_separator();
                        if ui.menu_item("编辑").icon(IconName::Edit).clicked() {
                            acts.push(CardAct::Edit);
                        }
                        if ui.menu_item("删除").icon(IconName::Trash).danger().clicked() {
                            acts.push(CardAct::Delete);
                        }
                    });
                });
                ui.text(&display)
                    .mono()
                    .text_sm()
                    .truncate()
                    .w_fill()
                    .when(masked, |e| e.muted());
            });
        ui.context_menu(&resp).children(|ui| {
            if ui.menu_item("复制值").icon(IconName::Copy).clicked() {
                acts.push(CardAct::CopyValue);
            }
            if ui.menu_item("复制名称").clicked() {
                acts.push(CardAct::CopyName);
            }
            if sensitive {
                if ui
                    .menu_item(if shown { "隐藏完整值" } else { "显示完整值" })
                    .icon(IconName::Eye)
                    .clicked()
                {
                    acts.push(CardAct::ToggleShow);
                }
            }
            ui.menu_separator();
            if ui.menu_item("编辑").icon(IconName::Edit).clicked() {
                acts.push(CardAct::Edit);
            }
            if ui.menu_item("删除").icon(IconName::Trash).danger().clicked() {
                acts.push(CardAct::Delete);
            }
        });
        for a in acts {
            self.handle_card_act(ui, a, v);
        }
    }

    fn handle_card_act(&mut self, ui: &mut Ui<'_>, act: CardAct, v: &VarView) {
        match act {
            CardAct::CopyValue => {
                ui.copy_text(&v.value);
                self.toast(ToastTone::Success, "已复制变量值", Some(v.name.clone()));
            }
            CardAct::CopyName => {
                ui.copy_text(&v.name);
                self.toast(ToastTone::Success, "已复制变量名", Some(v.name.clone()));
            }
            CardAct::ToggleShow => {
                let key = (v.scope, v.name.clone());
                if !self.show_full.remove(&key) {
                    self.show_full.insert(key);
                }
            }
            CardAct::Open => {
                let result = if is_url(&v.value) {
                    platform::open_url(&v.value)
                } else {
                    let expanded = PathCache::expand(&self.snap, &v.value);
                    platform::open_path(Path::new(&expanded))
                };
                if let Err(e) = result {
                    self.toast(ToastTone::Danger, "打开失败", Some(format!("{e:#}")));
                }
            }
            CardAct::Edit => self.open_editor(v),
            CardAct::Delete => self.ask_delete(v.scope, &v.name),
        }
    }

    pub(crate) fn open_new_editor(&mut self, scope: Scope) {
        self.var_editor = Some(VarEditor {
            original: None,
            scope,
            name: String::new(),
            value: String::new(),
            enabled: true,
            kv: String::new(),
            alt_value: String::new(),
            alt_note: String::new(),
            editing_note: None,
            error: None,
        });
        self.pending_effects.push(Effect::OpenDialog("var-editor"));
    }

    pub(crate) fn open_editor(&mut self, v: &VarView) {
        if !v.value.is_empty() && !is_path_list_var(&v.name, &v.value) {
            logic::add_alternative(&mut self.data, v.scope, &v.name, &v.value, None);
            self.save_store();
        }
        self.var_editor = Some(VarEditor {
            original: Some(v.name.clone()),
            scope: v.scope,
            name: v.name.clone(),
            value: v.value.clone(),
            enabled: !v.disabled,
            kv: String::new(),
            alt_value: String::new(),
            alt_note: String::new(),
            editing_note: None,
            error: None,
        });
        self.pending_effects.push(Effect::OpenDialog("var-editor"));
    }

    fn ask_delete(&mut self, scope: Scope, name: &str) {
        self.pending_delete = Some((scope, name.to_string()));
        self.pending_effects.push(Effect::OpenDialog("delete-var"));
    }

    fn delete_var(&mut self, scope: Scope, name: &str) {
        let mut ops = Vec::new();
        if let Some(cur) = self.snap.find(scope, name) {
            ops.push(EnvOp::delete(cur.name.clone()));
        }
        let n = name.to_string();
        let mut change = Change::new(format!("变量 \"{name}\" 删除成功"))
            .effect(Effect::ClearPathEdit(scope, name.to_string()));
        if !ops.is_empty() {
            change = change.ops(scope, ops);
        }
        change = change.update(move |data| {
            logic::remove_disabled(data, scope, &n);
            logic::remove_all_alternatives(data, scope, &n);
        });
        self.submit(change);
    }

    // ------------------------------------------------------------ 变量编辑抽屉

    fn var_editor_body(&mut self, ui: &mut Ui<'_>, ed: &mut VarEditor) {
        let t = ui.theme();
        let busy = self.tasks.applying;
        if ed.scope == Scope::System && !self.is_admin {
            ui.alert("当前为非管理员身份，保存系统变量时将弹出 UAC 授权窗口。")
                .warning()
                .icon(IconName::Shield);
        }
        if let Some(err) = ed.error.clone() {
            ui.alert(&err).danger().icon(IconName::Error);
        }
        ui.scroll().w_fill().h_fill().children(|ui| {
            ui.column().w_fill().gap(12).children(|ui| {
                let label = if ed.enabled {
                    "已启用（写入注册表）"
                } else {
                    "已禁用（仅保存在本地，不写入注册表）"
                };
                ui.switch(&mut ed.enabled, label);

                ui.field("快速输入").description("粘贴 KEY=VALUE 可自动拆分到变量名和变量值").children(|ui| {
                    ui.row().w_fill().gap(8).children(|ui| {
                        let submitted = ui.text_input(&mut ed.kv).placeholder("KEY=VALUE").mono().submitted();
                        if ui.button("解析").small().clicked() || submitted {
                            if let Some((k, v)) = logic::parse_kv(&ed.kv) {
                                ed.name = k;
                                ed.value = v;
                                ed.kv.clear();
                                ed.error = None;
                            } else if !ed.kv.trim().is_empty() {
                                ed.error = Some("无法解析，请输入 KEY=VALUE 格式".into());
                            }
                        }
                    });
                });

                ui.field("变量名").required().children(|ui| {
                    let mut inp = ui.text_input(&mut ed.name).placeholder("例如 JAVA_HOME").mono();
                    if ed.original.is_none() {
                        inp = inp.autofocus();
                    }
                    drop(inp);
                });

                ui.field("变量值").required().children(|ui| {
                    let sensitive = self.data.settings.is_sensitive(&ed.name);
                    let mut area = ui.textarea(&mut ed.value).mono().max_rows(8).placeholder("变量值");
                    if sensitive {
                        area = area.password().revealable();
                    }
                    drop(area);
                });

                let name = ed.name.trim().to_string();
                if !name.is_empty() && !is_path_list_var(&name, &ed.value) {
                    ui.separator();
                    ui.text("备用值").font_semibold();
                    let alts = logic::alternatives(&self.data, ed.scope, &name).to_vec();
                    let mut act: Option<AltAct> = None;
                    ui.row().w_fill().gap(6).children(|ui| {
                        ui.text_input(&mut ed.alt_value).placeholder("备用值").mono();
                        ui.text_input(&mut ed.alt_note).placeholder("备注（可选）").w(140);
                        if ui.button("添加").small().icon(IconName::Plus).clicked() {
                            act = Some(AltAct::Add);
                        }
                    });
                    if alts.is_empty() {
                        ui.text("暂无备用值。保存当前值或切换后会自动记录。")
                            .text_sm()
                            .muted();
                    } else {
                        ui.column().w_fill().gap(4).children(|ui| {
                            for (i, a) in alts.iter().enumerate() {
                                ui.key(i, |ui| {
                                    let is_current = a.value == ed.value;
                                    ui.row()
                                        .w_fill()
                                        .gap(6)
                                        .items_center()
                                        .p(6)
                                        .bg(t.background)
                                        .border(1, t.border)
                                        .rounded(t.radius)
                                        .children(|ui| {
                                            if is_current {
                                                ui.badge("当前").primary();
                                            }
                                            let editing_this = ed
                                                .editing_note
                                                .as_ref()
                                                .is_some_and(|(v, _)| *v == a.value);
                                            if editing_this {
                                                if let Some((_, draft)) = ed.editing_note.as_mut() {
                                                    let submitted = ui
                                                        .text_input(draft)
                                                        .small()
                                                        .w(160)
                                                        .placeholder("备注")
                                                        .autofocus()
                                                        .submitted();
                                                    if submitted || ui.button("保存").small().primary().clicked() {
                                                        act = Some(AltAct::SaveNote);
                                                    }
                                                    if ui.button("取消").small().clicked() {
                                                        act = Some(AltAct::CancelNote);
                                                    }
                                                }
                                            } else {
                                                ui.column().w_fill().gap(0).children(|ui| {
                                                    ui.text(&a.value)
                                                        .mono()
                                                        .text_sm()
                                                        .truncate()
                                                        .w_fill();
                                                    if !a.note.is_empty() {
                                                        ui.text(&a.note)
                                                            .text_sm()
                                                            .muted()
                                                            .truncate()
                                                            .w_fill();
                                                    }
                                                });
                                                if ui
                                                    .button("")
                                                    .icon(IconName::Check)
                                                    .icon_only()
                                                    .ghost()
                                                    .small()
                                                    .tooltip("使用此值")
                                                    .disabled(is_current)
                                                    .clicked()
                                                {
                                                    act = Some(AltAct::Apply(i));
                                                }
                                                if ui
                                                    .button("")
                                                    .icon(IconName::Edit)
                                                    .icon_only()
                                                    .ghost()
                                                    .small()
                                                    .tooltip("编辑备注")
                                                    .clicked()
                                                {
                                                    act = Some(AltAct::EditNote(i));
                                                }
                                                if ui
                                                    .button("")
                                                    .icon(IconName::Trash)
                                                    .icon_only()
                                                    .ghost()
                                                    .small()
                                                    .tooltip("删除备用值")
                                                    .clicked()
                                                {
                                                    act = Some(AltAct::Delete(i));
                                                }
                                            }
                                        });
                                });
                            }
                        });
                    }
                    if let Some(a) = act {
                        self.apply_alt_act(ed, &name, &alts, a);
                    }
                }
            });
        });
        ui.separator();
        let mut save = false;
        let mut cancel = false;
        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if ui.button("取消").clicked() {
                cancel = true;
            }
            if ui
                .button("保存")
                .primary()
                .icon(IconName::Save)
                .loading(busy)
                .disabled(busy)
                .clicked()
            {
                save = true;
            }
        });
        if ui.action(Cmd::Save) && !busy {
            save = true;
        }
        if cancel {
            ui.close_dialog("var-editor");
            return;
        }
        let mut do_save = false;
        if save {
            let name = ed.name.trim().to_string();
            if name.is_empty() || ed.value.is_empty() {
                ed.error = Some("请填写完整的变量信息".into());
                self.toast(ToastTone::Warning, "请填写完整的变量信息", None);
            } else if let Err(e) = validate_name(&name) {
                ed.error = Some(format!("{e:#}"));
            } else if ed.original.is_none() && self.snap.find(ed.scope, &name).is_some() {
                self.pending_overwrite = true;
                self.pending_effects.push(Effect::OpenDialog("overwrite-var"));
            } else {
                ed.error = None;
                do_save = true;
            }
        }
        if self.pending_overwrite {
            let name = ed.name.trim().to_string();
            let confirmed = ui
                .alert_dialog("overwrite-var", "变量已存在")
                .description(format!("变量 \"{name}\" 已存在，是否覆盖？"))
                .confirm("覆盖")
                .cancel("取消")
                .confirmed();
            if confirmed {
                self.pending_overwrite = false;
                ed.error = None;
                do_save = true;
            } else if ui.dialog_dismissed("overwrite-var") {
                self.pending_overwrite = false;
            }
        }
        if do_save {
            self.save_var(ed);
        }
    }

    fn apply_alt_act(&mut self, ed: &mut VarEditor, name: &str, alts: &[AltValue], act: AltAct) {
        match act {
            AltAct::Add => {
                let v = ed.alt_value.trim().to_string();
                if v.is_empty() {
                    self.toast(ToastTone::Warning, "请输入备用值", None);
                    return;
                }
                let note = ed.alt_note.trim().to_string();
                logic::add_alternative(&mut self.data, ed.scope, name, &v, Some(note.as_str()));
                self.save_store();
                ed.alt_value.clear();
                ed.alt_note.clear();
                self.toast(ToastTone::Success, "已添加备用值", None);
            }
            AltAct::Apply(i) => {
                let Some(a) = alts.get(i) else { return };
                let val = a.value.clone();
                if ed.value != val {
                    let current = ed.value.clone();
                    if !current.is_empty() && !is_path_list_var(name, &current) {
                        logic::add_alternative(&mut self.data, ed.scope, name, &current, None);
                        self.save_store();
                    }
                    ed.value = val;
                }
            }
            AltAct::Delete(i) => {
                let Some(a) = alts.get(i) else { return };
                let val = a.value.clone();
                logic::remove_alternative(&mut self.data, ed.scope, name, &val);
                self.save_store();
                if ed.editing_note.as_ref().is_some_and(|(v, _)| *v == val) {
                    ed.editing_note = None;
                }
                self.toast(ToastTone::Success, "已删除备用值", None);
            }
            AltAct::EditNote(i) => {
                if let Some(a) = alts.get(i) {
                    ed.editing_note = Some((a.value.clone(), a.note.clone()));
                }
            }
            AltAct::SaveNote => {
                if let Some((v, draft)) = ed.editing_note.take() {
                    let note = draft.trim().to_string();
                    logic::set_alternative_note(&mut self.data, ed.scope, name, &v, &note);
                    self.save_store();
                    let msg = if note.is_empty() { "备注已删除" } else { "备注已更新" };
                    self.toast(ToastTone::Success, msg, None);
                }
            }
            AltAct::CancelNote => ed.editing_note = None,
        }
    }

    fn save_var(&mut self, ed: &VarEditor) {
        let name = ed.name.trim().to_string();
        let value = ed.value.clone();
        let scope = ed.scope;
        let enabled = ed.enabled;
        let original = ed.original.clone();
        let is_edit = original.is_some();
        let renamed = original.as_ref().is_some_and(|o| *o != name);
        let suffix = if enabled { "" } else { "（已禁用）" };
        let msg = format!(
            "变量 \"{name}\" {}成功{suffix}",
            if is_edit { "更新" } else { "添加" }
        );
        let mut ops: Vec<EnvOp> = Vec::new();
        if renamed {
            if let Some(old) = &original {
                if let Some(cur) = self.snap.find(scope, old) {
                    ops.push(EnvOp::delete(cur.name.clone()));
                }
            }
        }
        if enabled {
            ops.push(EnvOp::set(name.clone(), value.clone()));
        } else if let Some(cur) = self.snap.find(scope, &name) {
            ops.push(EnvOp::delete(cur.name.clone()));
        }
        let mut change = Change::new(msg).effect(Effect::CloseDialog("var-editor"));
        if !ops.is_empty() {
            change = change.ops(scope, ops);
        }
        let n2 = name.clone();
        let v2 = value.clone();
        let orig = original.clone();
        change = change.update(move |data| {
            if let Some(old) = &orig {
                if *old != n2 {
                    logic::move_alternatives(data, scope, old, &n2);
                    logic::remove_disabled(data, scope, old);
                }
            }
            if enabled {
                logic::remove_disabled(data, scope, &n2);
            } else {
                data.disabled.get_mut(scope).insert(
                    n2.clone(),
                    DisabledVar {
                        value: v2.clone(),
                        disabled_at: now_ms(),
                    },
                );
            }
        });
        self.submit(change);
    }

    fn var_editor_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(mut ed) = self.var_editor.take() else {
            return;
        };
        let title = if ed.original.is_some() { "编辑变量" } else { "添加变量" };
        let heading = format!("{title}（{}）", ed.scope.label());
        ui.sheet("var-editor")
            .title(heading)
            .side(Side::Right)
            .size(560)
            .children(|ui| {
                self.var_editor_body(ui, &mut ed);
            });
        let keep = (ui.is_dialog_open("var-editor") || self.pending_open("var-editor"))
            && !self.pending_close("var-editor")
            && !ui.dialog_dismissed("var-editor");
        if keep {
            self.var_editor = Some(ed);
        } else {
            self.pending_overwrite = false;
        }
    }

    // ------------------------------------------------------------ 对话框

    pub(crate) fn home_dialogs(&mut self, ui: &mut Ui<'_>) {
        self.var_editor_sheet(ui);

        if let Some((scope, name)) = self.pending_delete.clone() {
            let confirmed = ui
                .alert_dialog("delete-var", "确认删除")
                .description(format!(
                    "确定要删除变量 \"{name}\" 吗？此操作将从注册表和插件存储中永久删除该变量。"
                ))
                .confirm("删除")
                .cancel("取消")
                .danger()
                .confirmed();
            if confirmed {
                self.pending_delete = None;
                self.delete_var(scope, &name);
            } else if ui.dialog_dismissed("delete-var") {
                self.pending_delete = None;
            } else if !ui.is_dialog_open("delete-var") && !self.pending_open("delete-var") {
                self.pending_delete = None;
            }
        }

        self.path_check_sheet(ui);
        self.path_diff_sheet(ui);
        self.global_check_sheet(ui);
    }

    fn path_check_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(mut st) = self.path_check.take() else {
            return;
        };
        let t = ui.theme();
        let mut confirm = false;
        let mut cancel = false;
        ui.sheet("path-check")
            .title("路径检测结果")
            .size(640)
            .children(|ui| {
                ui.text(format!("变量名: {}", st.name)).font_semibold();
                if st.dup_removed > 0 {
                    ui.text(format!("已自动删除重复路径: {} 项", st.dup_removed))
                        .text_color(t.accent);
                }
                ui.text(format!("发现不存在路径: {} 项", st.missing.len()))
                    .font_semibold()
                    .text_color(t.danger);
                let total = st.missing.len();
                let sel = st.missing.iter().filter(|m| m.selected).count();
                let mut all = sel == total && total > 0;
                let was_all = all;
                ui.checkbox(&mut all, format!("全选 ({sel}/{total})"))
                    .indeterminate(sel > 0 && sel < total);
                if all != was_all {
                    for m in &mut st.missing {
                        m.selected = all;
                    }
                }
                ui.scroll().w_fill().h_fill().bordered().rounded(t.radius).p(8).children(|ui| {
                    ui.column().w_fill().gap(6).children(|ui| {
                        for m in &mut st.missing {
                            ui.checkbox(&mut m.selected, &m.path);
                        }
                    });
                });
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button("保留").clicked() {
                        cancel = true;
                    }
                    if ui.button("删除选中项").danger().icon(IconName::Trash).clicked() {
                        confirm = true;
                    }
                });
            });
        let open_after = self.pending_open("path-check") || ui.is_dialog_open("path-check");
        let dismissed = ui.dialog_dismissed("path-check");
        let mut close = false;
        if confirm {
            let chosen: Vec<usize> = st
                .missing
                .iter()
                .filter(|m| m.selected)
                .map(|m| m.index)
                .collect();
            if chosen.is_empty() {
                self.toast(ToastTone::Info, "未删除任何路径", None);
            } else {
                let count = chosen.len();
                let key = (st.scope, st.name.clone());
                if let Some(items) = self.path_edits.get_mut(&key) {
                    let set: HashSet<usize> = chosen.into_iter().collect();
                    let kept: Vec<String> = items
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| !set.contains(i))
                        .map(|(_, s)| s.clone())
                        .collect();
                    *items = kept;
                }
                self.toast(
                    ToastTone::Success,
                    format!("已删除 {count} 个不存在的路径"),
                    None,
                );
                close = true;
            }
        } else if cancel || dismissed {
            close = true;
        }
        if close {
            ui.close_dialog("path-check");
        } else if open_after {
            self.path_check = Some(st);
        }
    }

    fn path_diff_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(st) = self.path_diff.take() else {
            return;
        };
        let t = ui.theme();
        let mut confirm = false;
        let mut cancel = false;
        ui.sheet("path-diff")
            .title("确认保存修改")
            .size(600)
            .children(|ui| {
                ui.text(format!(
                    "变量 \"{}\" 的路径修改：新增 {} 项，删除 {} 项",
                    st.name, st.added, st.removed
                ))
                .muted()
                .text_sm();
                ui.scroll()
                    .w_fill()
                    .h_fill()
                    .bordered()
                    .rounded(t.radius)
                    .p(8)
                    .children(|ui| {
                        ui.column().w_fill().gap(4).children(|ui| {
                            for r in &st.rows {
                                let (prefix, color) = match r.status {
                                    PathStatus::Added => ("+", t.success),
                                    PathStatus::Removed => ("-", t.danger),
                                    PathStatus::Unchanged => (" ", t.foreground),
                                };
                                ui.row().w_fill().gap(6).children(|ui| {
                                    ui.text(prefix).mono().text_color(color).font_bold();
                                    ui.text(&r.path)
                                        .mono()
                                        .text_sm()
                                        .selectable()
                                        .w_fill()
                                        .text_color(color);
                                });
                            }
                        });
                    });
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                    if ui.button("确认保存").primary().icon(IconName::Save).clicked() {
                        confirm = true;
                    }
                });
            });
        let open_after = self.pending_open("path-diff") || ui.is_dialog_open("path-diff");
        let dismissed = ui.dialog_dismissed("path-diff");
        let mut close = false;
        if confirm {
            let value = st.new_items.join(";");
            if value.is_empty() {
                self.toast(ToastTone::Warning, "路径列表为空，已取消保存", None);
                close = true;
            } else if self.submit_path_value(st.scope, &st.name, st.disabled, value, true) {
                close = true;
            }
        } else if cancel || dismissed {
            close = true;
        }
        if close {
            ui.close_dialog("path-diff");
        } else if open_after {
            self.path_diff = Some(st);
        }
    }

    fn global_check_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(mut st) = self.global_check.take() else {
            return;
        };
        let t = ui.theme();
        let mut confirm = false;
        let mut cancel = false;
        ui.sheet("global-check")
            .title("路径检测结果")
            .size(680)
            .children(|ui| {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.badge(format!("检测到 {} 个路径", st.check.total));
                    ui.badge(format!("✓ 存在: {} 个", st.check.exist)).success();
                    ui.badge(format!("✗ 不存在: {} 个", st.check.missing.len())).danger();
                });
                if st.check.missing.is_empty() {
                    ui.text("未发现不存在的路径").text_color(t.success);
                } else {
                    let total = st.check.missing.len();
                    let sel = st.check.missing.iter().filter(|c| c.selected).count();
                    let mut all = sel == total && total > 0;
                    let was_all = all;
                    ui.checkbox(&mut all, format!("全选 ({sel}/{total})"))
                        .indeterminate(sel > 0 && sel < total);
                    if all != was_all {
                        for c in &mut st.check.missing {
                            c.selected = all;
                        }
                    }
                    ui.scroll()
                        .w_fill()
                        .h_fill()
                        .bordered()
                        .rounded(t.radius)
                        .p(8)
                        .children(|ui| {
                            ui.column().w_fill().gap(6).children(|ui| {
                                for c in &mut st.check.missing {
                                    let label = match &c.item {
                                        CheckItem::Var { name, value } => {
                                            format!("[{}] {} = {}", c.scope.label(), name, value)
                                        }
                                        CheckItem::PathItem { name, item } => {
                                            format!("[{}] {}: {}", c.scope.label(), name, item)
                                        }
                                    };
                                    ui.checkbox(&mut c.selected, label);
                                }
                            });
                        });
                }
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button("关闭").clicked() {
                        cancel = true;
                    }
                    if ui.button("删除选中项").danger().icon(IconName::Trash).clicked() {
                        confirm = true;
                    }
                });
            });
        let open_after = self.pending_open("global-check") || ui.is_dialog_open("global-check");
        let dismissed = ui.dialog_dismissed("global-check");
        let mut close = false;
        if confirm {
            let selected: Vec<logic::Candidate> = st
                .check
                .missing
                .iter()
                .filter(|c| c.selected)
                .cloned()
                .collect();
            if selected.is_empty() {
                self.toast(ToastTone::Info, "未选中任何项目", None);
            } else {
                let r = logic::removal_ops(&self.snap, &selected);
                let mut parts = Vec::new();
                if r.vars > 0 {
                    parts.push(format!("{} 个变量", r.vars));
                }
                if r.items > 0 {
                    parts.push(format!("{} 个 Path 路径项", r.items));
                }
                if !r.skipped.is_empty() {
                    self.toast(
                        ToastTone::Warning,
                        "以下 Path 变量删除后将为空，已跳过",
                        Some(r.skipped.join("、")),
                    );
                }
                if r.system.is_empty() && r.user.is_empty() {
                    if r.skipped.is_empty() {
                        self.toast(ToastTone::Info, "未删除任何内容", None);
                    }
                    close = true;
                } else {
                    let msg = format!("已删除 {}", parts.join("、"));
                    let change = Change::new(msg)
                        .ops(Scope::System, r.system)
                        .ops(Scope::User, r.user)
                        .effect(Effect::CloseDialog("global-check"));
                    if self.submit(change) {
                        close = true;
                    }
                }
            }
        } else if cancel || dismissed {
            close = true;
        }
        if close {
            ui.close_dialog("global-check");
        } else if open_after {
            self.global_check = Some(st);
        }
    }
}
