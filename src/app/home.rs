//! 主页：环境变量面板、Path 编辑、变量编辑抽屉、路径检测与差异。

use std::collections::HashSet;
use std::path::Path;

use cpui::{FontWeight, IconName, TableColumn, Ui};

use crate::app::highlight;
use crate::app::logic::{self, CheckItem, GlobalCheck, PathCache, VarView, join_path_items};
use crate::app::ops::{Change, Effect};
use crate::app::{Cmd, RsenvApp, ToastTone};
use crate::core::diff::{PathDiffRow, PathStatus, diff_paths};
use crate::core::env::Snapshot;
use crate::core::model::{AltValue, EnvOp, LayoutMode, Scope};
use crate::core::path_var::{
    PathKind, is_checkable_windows_path, is_path_like, is_path_list_var, is_url, split_path_value,
};
use crate::core::registry::{validate_name, validate_value};
use crate::core::store::AppData;
use crate::platform;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverwriteKind {
    NameExists,
    ExternalModified,
}

#[derive(Clone, Debug)]
pub struct VarEditor {
    pub original: Option<String>,
    /// 打开编辑抽屉时该变量在注册表中的基准值，用于检测并发外部修改
    pub base_value: Option<String>,
    pub base_disabled: bool,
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
    CopyKv,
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
                if let Some(err) = self.snap_err.clone() {
                    ui.alert(&err)
                        .danger()
                        .title(crate::t!("home-load-failed"))
                        .icon(IconName::Error);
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

    pub fn toggle_panel(&mut self, key: &str) {
        let p = &mut self.data.ui.panels;
        if let Some(i) = p.iter().position(|k| k == key) {
            p.remove(i);
        } else {
            p.push(key.to_string());
        }
        self.save_store();
    }

    fn path_card_state_key(scope: Scope, name: &str) -> String {
        let s = match scope {
            Scope::System => "system",
            Scope::User => "user",
        };
        format!("{s}:{}", name.to_ascii_lowercase())
    }

    fn path_card_open(&mut self, key: &(Scope, String)) -> bool {
        if let Some(&v) = self.path_open.get(key) {
            return v;
        }
        let state_key = Self::path_card_state_key(key.0, &key.1);
        let v = self
            .data
            .ui
            .path_cards
            .get(&state_key)
            .copied()
            .unwrap_or_else(|| key.1.eq_ignore_ascii_case("path"));
        self.path_open.insert(key.clone(), v);
        v
    }

    fn set_path_card_open(&mut self, key: &(Scope, String), open: bool) {
        self.path_open.insert(key.clone(), open);
        let state_key = Self::path_card_state_key(key.0, &key.1);
        self.data.ui.path_cards.insert(state_key, open);
        self.save_store();
    }

    pub(crate) fn run_global_check(&mut self) {
        let snap = &self.snap;
        let cache = &self.path_cache;
        let check = logic::global_check(snap, |expanded| cache.kind_expanded(expanded));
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
        let path_count: usize = vars
            .iter()
            .map(|v| {
                self.path_edits
                    .get(&(v.scope, v.name.clone()))
                    .map_or_else(|| split_path_value(&v.value).len(), Vec::len)
            })
            .sum();
        let single = vars.len() == 1;
        let single_key = single.then(|| (scope, vars[0].name.clone()));
        let single_disabled = single && vars[0].disabled;
        let mut original = String::new();
        let mut dirty = false;
        if let Some(k) = &single_key {
            original = vars[0].value.clone();
            let items = self
                .path_edits
                .entry(k.clone())
                .or_insert_with(|| split_path_value(&original));
            let base = self.path_bases.entry(k.clone()).or_insert_with(|| original.clone());
            if !logic::path_dirty(items, base) {
                let fresh = split_path_value(&original);
                if *items != fresh {
                    *items = fresh;
                }
                *base = original.clone();
            }
            dirty = logic::path_dirty(items, &original);
        }
        let t = ui.theme();
        let mut toggle = false;
        let mut add = false;
        let mut save = false;
        let mut cancel = false;
        let mut diff = false;
        let mut check = false;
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
                            .tooltip(if expanded {
                                crate::t!("home-collapse")
                            } else {
                                crate::t!("home-expand")
                            })
                            .clicked()
                        {
                            toggle = true;
                        }
                        ui.text(crate::t!("home-path-panel-title", scope = scope.label()))
                            .font_semibold();
                        ui.badge(crate::t!("home-path-count", count = path_count));
                        ui.spacer();
                        if single && dirty {
                            if ui
                                .button(crate::t!("home-check-paths"))
                                .icon(IconName::FileSearch)
                                .small()
                                .clicked()
                            {
                                check = true;
                            }
                        }
                        if ui
                            .button(crate::t!("home-add-path"))
                            .icon(IconName::Plus)
                            .small()
                            .clicked()
                        {
                            add = true;
                        }
                        if single && dirty {
                            if ui
                                .button(crate::t!("home-diff"))
                                .icon(IconName::FileDiff)
                                .small()
                                .clicked()
                            {
                                diff = true;
                            }
                            if ui
                                .button(crate::t!("home-cancel"))
                                .icon(IconName::Undo)
                                .small()
                                .clicked()
                            {
                                cancel = true;
                            }
                            if ui
                                .button(crate::t!("home-save"))
                                .icon(IconName::Save)
                                .primary()
                                .small()
                                .clicked()
                            {
                                save = true;
                            }
                        }
                    });
                if (toggle || head.clicked()) && !(add || save || cancel || diff || check) {
                    self.toggle_panel(key);
                }
                let open_now = self.data.ui.panels.iter().any(|k| k == key) || !q.is_empty();
                ui.reveal(("path-body", scope), open_now).children(|ui, _shown| {
                    if vars.is_empty() {
                        let msg = if q.is_empty() {
                            crate::t!("home-path-empty", scope = scope.label())
                        } else {
                            crate::t!("home-path-no-match").to_string()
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
        if let Some(k) = &single_key {
            let name = k.1.clone();
            if save {
                self.save_path_var(scope, &name);
            }
            if cancel {
                self.path_edits.remove(k);
                self.path_bases.remove(k);
            }
            if diff {
                self.open_path_diff(scope, &name, &original, single_disabled);
            }
            if check {
                self.check_path_var(scope, &name);
            }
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
        self.path_bases
            .entry(key.clone())
            .or_insert_with(|| v.value.clone());
        let items = self
            .path_edits
            .entry(key.clone())
            .or_insert_with(|| split_path_value(&v.value));
        items.push(String::new());
        self.set_path_card_open(&key, true);
    }

    fn path_var_block(&mut self, ui: &mut Ui<'_>, snap: &Snapshot, v: &VarView, flat: bool) {
        let t = ui.theme();
        let scope = v.scope;
        let key = (scope, v.name.clone());
        let original = v.value.clone();
        let query = self.query.clone();
        {
            let items = self
                .path_edits
                .entry(key.clone())
                .or_insert_with(|| split_path_value(&original));
            let base = self.path_bases.entry(key.clone()).or_insert_with(|| original.clone());
            if !logic::path_dirty(items, base) {
                let fresh = split_path_value(&original);
                if *items != fresh {
                    *items = fresh;
                }
                *base = original.clone();
            }
        }
        let dirty = self
            .path_edits
            .get(&key)
            .is_some_and(|it| logic::path_dirty(it, &original));
        let len = self.path_edits.get(&key).map_or(0, Vec::len);
        let open = self.path_card_open(&key);
        if flat {
            self.path_var_body(ui, snap, &key);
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
                            .tooltip(if open {
                                crate::t!("home-collapse")
                            } else {
                                crate::t!("home-expand")
                            })
                            .clicked()
                        {
                            toggle_open = true;
                        }
                        let mut name_el = highlight::rich(
                            ui,
                            &v.name,
                            &query,
                            true,
                            Some(FontWeight::SEMIBOLD),
                        );
                        if dirty {
                            name_el = name_el.text_color(t.warning);
                        }
                        drop(name_el);
                        ui.badge(crate::t!("home-path-count", count = len));
                        if v.disabled {
                            ui.badge(crate::t!("home-disabled")).warning();
                        }
                        if dirty {
                            ui.badge(crate::t!("home-modified")).warning();
                        }
                        ui.spacer();
                        if ui
                            .button(crate::t!("home-check-paths"))
                            .icon(IconName::FileSearch)
                            .small()
                            .clicked()
                        {
                            check = true;
                        }
                        if ui
                            .button(crate::t!("home-add-path"))
                            .icon(IconName::Plus)
                            .small()
                            .clicked()
                        {
                            add = true;
                        }
                        if dirty {
                            if ui
                                .button(crate::t!("home-diff"))
                                .icon(IconName::FileDiff)
                                .small()
                                .clicked()
                            {
                                diff = true;
                            }
                            if ui
                                .button(crate::t!("home-cancel"))
                                .icon(IconName::Undo)
                                .small()
                                .clicked()
                            {
                                cancel = true;
                            }
                            if ui
                                .button(crate::t!("home-save"))
                                .icon(IconName::Save)
                                .primary()
                                .small()
                                .clicked()
                            {
                                save = true;
                            }
                        }
                    });
                if (toggle_open || head.clicked()) && !(add || save || cancel || diff || check) {
                    let cur = self.path_card_open(&key);
                    self.set_path_card_open(&key, !cur);
                }
                if add {
                    let items = self
                        .path_edits
                        .entry(key.clone())
                        .or_insert_with(|| split_path_value(&original));
                    items.push(String::new());
                    self.set_path_card_open(&key, true);
                }
                let open_now = self.path_card_open(&key);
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
            self.path_bases.remove(&key);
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
            ui.text(crate::t!("home-path-list-empty")).muted().text_sm();
            return;
        }
        let mut acts: Vec<PathRowAct> = Vec::new();
        let query = self.query.clone();
        let hl = t.warning.alpha(0.35);
        let current = self.current_search_hit();
        let active_row = match &current {
            Some(logic::SearchHit::PathItem { scope, name, index })
                if *scope == key.0 && name.eq_ignore_ascii_case(&key.1) =>
            {
                Some(*index)
            }
            _ => None,
        };
        let scroll_to = active_row.and_then(|row| {
            let hit = logic::SearchHit::PathItem { scope: key.0, name: key.1.clone(), index: row };
            self.take_pending_scroll(&hit).then_some(row)
        });
        if let Some(items) = self.path_edits.get_mut(key) {
            let cache = &self.path_cache;
            let list = ui
                .list(n)
                .row_height(42)
                .h(((n as f32) * 42.0 + 4.0).min(440.0))
                .bordered()
                .rounded_md()
                .show(|ui, i| {
                    let row = ui.row().w_fill().h_fill().gap(6).px(8).items_center();
                    let row = if active_row == Some(i) {
                        row.bg(t.accent.alpha(0.10)).rounded(t.radius)
                    } else {
                        row
                    };
                    row.children(|ui| {
                        let raw = items[i].clone();
                        let kind = if raw.trim().is_empty() {
                            PathKind::Missing
                        } else {
                            cache.kind_for(snap, key.0, &raw)
                        };
                        match kind {
                            PathKind::Missing => {
                                ui.icon(IconName::Error).size(16).text_color(t.danger);
                            }
                            PathKind::File | PathKind::Dir => {
                                ui.icon(IconName::Success).size(16).text_color(t.success);
                            }
                        }
                        let ranges = logic::highlight_ranges(&items[i], &query);
                        let mut input = ui
                            .text_input(&mut items[i])
                            .mono()
                            .small()
                            .placeholder(crate::t!("home-path-placeholder"));
                        for r in ranges {
                            input = input.highlight(r, hl);
                        }
                        drop(input);
                        if ui
                            .button("")
                            .icon(IconName::FolderOpen)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(crate::t!("home-open-dir"))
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
                            .tooltip(crate::t!("home-insert-path"))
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
                            .tooltip(crate::t!("home-remove-path"))
                            .clicked()
                        {
                            acts.push(PathRowAct::Delete(i));
                        }
                    });
                });
            if let Some(index) = scroll_to {
                ui.scroll_to_row(&list, index);
                ui.scroll_into_view(&list);
            }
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
                    let expanded = PathCache::expand_for(snap, key.0, &raw);
                    if let Err(e) = platform::open_path(Path::new(&expanded)) {
                        self.toast(
                            ToastTone::Danger,
                            crate::t!("home-open-failed"),
                            Some(format!("{e:#}")),
                        );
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
                .filter(|(_, s)| {
                    let expanded = PathCache::expand_for(snap, scope, s);
                    is_checkable_windows_path(&expanded)
                        && cache.kind_expanded(&expanded) == PathKind::Missing
                })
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
                    crate::t!("home-check-with-dup", dup = dup),
                    None,
                );
            } else {
                self.toast(ToastTone::Success, crate::t!("home-check-clean"), None);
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
            self.toast(ToastTone::Warning, crate::t!("home-path-empty-save"), None);
            return;
        }
        let disabled = self.snap.find(scope, name).is_none()
            && self
                .data
                .disabled
                .get(scope)
                .keys()
                .any(|k| k.eq_ignore_ascii_case(name));
        self.try_submit_path_value(scope, name, disabled, joined, true);
    }

    fn path_changed_externally(&self, scope: Scope, name: &str, disabled: bool) -> bool {
        if disabled {
            return false;
        }
        let key = (scope, name.to_string());
        let Some(base) = self.path_bases.get(&key) else {
            return false;
        };
        let current = self
            .snap
            .find(scope, name)
            .map(|v| v.value.as_str())
            .unwrap_or("");
        current != base.as_str()
    }

    fn try_submit_path_value(
        &mut self,
        scope: Scope,
        name: &str,
        disabled: bool,
        value: String,
        clear_edit: bool,
    ) -> bool {
        if self.path_changed_externally(scope, name, disabled) {
            self.pending_path_conflict = Some((scope, name.to_string(), disabled, value));
            self.pending_effects.push(Effect::OpenDialog("path-external-conflict"));
            return false;
        }
        self.submit_path_value(scope, name, disabled, value, clear_edit)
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
        let msg = if disabled {
            crate::t!("home-var-updated-disabled", name = &name)
        } else {
            crate::t!("home-var-updated", name = &name)
        };
        let mut change = Change::new(msg);
        if disabled {
            let n = name.clone();
            let val = value.clone();
            change = change.update(move |d| {
                logic::set_disabled(d, scope, &n, val);
            });
        } else {
            let expand = self
                .snap
                .find(scope, &name)
                .filter(|r| r.expand)
                .map(|_| true);
            change = change.ops(scope, vec![EnvOp::set_with_expand(name.clone(), value, expand)]);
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
        let show_full = &self.show_full;
        let vars: Vec<VarView> = logic::merged_vars(snap, data, scope)
            .into_iter()
            .filter(|v| !v.name.eq_ignore_ascii_case("path"))
            .filter(|v| {
                let masked = data.settings.is_sensitive(&v.name)
                    && !show_full.contains(&(v.scope, v.name.clone()));
                logic::matches_visible(v, &q, masked)
            })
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
                            .tooltip(if expanded {
                                crate::t!("home-collapse")
                            } else {
                                crate::t!("home-expand")
                            })
                            .clicked()
                        {
                            toggle = true;
                        }
                        ui.text(crate::t!("home-env-panel-title", scope = scope.label()))
                            .font_semibold();
                        ui.badge(crate::t!("home-env-count", count = vars.len()));
                        ui.spacer();
                        if ui
                            .button(crate::t!("home-add"))
                            .icon(IconName::Plus)
                            .small()
                            .clicked()
                        {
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
                            crate::t!("home-env-empty", scope = scope.label())
                        } else {
                            crate::t!("home-env-no-match").to_string()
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
                        self.var_table(ui, &vars, scope);
                    }
                });
            });
        if add {
            self.open_new_editor(scope);
        }
    }

    fn var_table(&mut self, ui: &mut Ui<'_>, vars: &[VarView], scope: Scope) {
        let cols = [
            TableColumn::new(crate::t!("home-col-name")).w(240),
            TableColumn::new(crate::t!("home-col-value")),
            TableColumn::new(crate::t!("home-col-actions")).w(140),
        ];
        let h = ((vars.len() + 1) as f32 * 34.0 + 24.0).min(560.0);
        let settings = self.data.settings.clone();
        let show_full = self.show_full.clone();
        let q = self.query.clone();
        let search_active = !q.is_empty();
        let current = self.current_search_hit();
        let hit_row = current.as_ref().and_then(|h| match h {
            logic::SearchHit::Var { scope: s, name } if *s == scope => {
                vars.iter().position(|v| v.name.eq_ignore_ascii_case(name))
            }
            _ => None,
        });
        let mut selected = if search_active {
            hit_row
        } else {
            self.table_selected
                .get(&scope)
                .copied()
                .flatten()
                .filter(|&r| r < vars.len())
        };
        let mut acts: Vec<(usize, CardAct)> = Vec::new();
        ui.table(&cols, vars.len())
            .selected(&mut selected)
            .row_height(34)
            .h(h)
            .show(|row, i| {
                let v = &vars[i];
                row.cell(|ui| {
                    let el = highlight::rich(ui, &v.name, &q, true, None).truncate().w_fill();
                    drop(el);
                });
                let sensitive = settings.is_sensitive(&v.name);
                let shown = show_full.contains(&(v.scope, v.name.clone()));
                let display = if sensitive && !shown {
                    logic::mask_value(&v.value)
                } else {
                    v.value.clone()
                };
                row.cell(|ui| {
                    let el = highlight::rich(ui, &display, &q, true, None).truncate().w_fill();
                    drop(el);
                });
                row.cell(|ui| {
                    ui.row().gap(2).children(|ui| {
                        if ui
                            .button("")
                            .icon(IconName::Copy)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(crate::t!("home-copy-value-tip"))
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
                            .tooltip(crate::t!("home-edit"))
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
                            .tooltip(crate::t!("home-delete"))
                            .clicked()
                        {
                            acts.push((i, CardAct::Delete));
                        }
                    });
                });
            });
        if search_active {
            // 点击到另一命中行时同步当前命中；否则下一帧恢复为当前命中行
            if let Some(row) = selected
                && Some(row) != hit_row
                && let Some(v) = vars.get(row)
                && let Some(idx) = self.search_hits.iter().position(|h| {
                    matches!(h, logic::SearchHit::Var { scope: s, name }
                        if *s == v.scope && name.eq_ignore_ascii_case(&v.name))
                })
            {
                self.search_hit = idx;
            }
            if hit_row.is_some()
                && let Some(hit) = current
            {
                self.take_pending_scroll(&hit);
            }
        } else {
            self.table_selected.insert(scope, selected);
        }
        for (i, a) in acts {
            if let Some(v) = vars.get(i) {
                self.handle_card_act(ui, a, v);
            }
        }
    }

    fn var_card(&mut self, ui: &mut Ui<'_>, v: &VarView) {
        let t = ui.theme();
        let q = self.query.clone();
        let hit = logic::SearchHit::Var { scope: v.scope, name: v.name.clone() };
        let is_current = !q.is_empty() && self.current_search_hit().as_ref() == Some(&hit);
        let scroll_here = is_current && self.take_pending_scroll(&hit);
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
            .bg(if is_current { t.accent.alpha(0.08) } else { t.background })
            .border(1, if is_current { t.accent } else { t.border })
            .rounded(t.radius_lg)
            .opacity(if v.disabled { 0.7 } else { 1.0 })
            .children_with_response(|ui| {
                ui.row().w_fill().gap(4).items_center().children(|ui| {
                    let name_el = highlight::rich(
                        ui,
                        &v.name,
                        &q,
                        false,
                        Some(FontWeight::SEMIBOLD),
                    )
                    .truncate()
                    .w_fill();
                    drop(name_el);
                    if v.disabled {
                        ui.badge(crate::t!("home-disabled")).warning();
                    }
                });
                let mut value_el = highlight::rich(ui, &display, &q, true, None)
                    .text_sm()
                    .truncate()
                    .w_fill();
                if masked {
                    value_el = value_el.muted();
                }
                drop(value_el);
            });
        if scroll_here {
            ui.scroll_into_view(&resp);
        }
        ui.context_menu(&resp).children(|ui| {
            if ui
                .menu_item(crate::t!("home-copy-key"))
                .icon(IconName::Copy)
                .clicked()
            {
                acts.push(CardAct::CopyName);
            }
            if ui
                .menu_item(crate::t!("home-copy-value"))
                .icon(IconName::Copy)
                .clicked()
            {
                acts.push(CardAct::CopyValue);
            }
            if ui
                .menu_item(crate::t!("home-copy-kv"))
                .icon(IconName::Copy)
                .clicked()
            {
                acts.push(CardAct::CopyKv);
            }
            if is_url(&v.value) {
                if ui
                    .menu_item(crate::t!("home-open-in-browser"))
                    .icon(IconName::Globe)
                    .clicked()
                {
                    acts.push(CardAct::Open);
                }
            } else if is_path_like(&v.value) {
                if ui
                    .menu_item(crate::t!("home-open"))
                    .icon(IconName::FolderOpen)
                    .clicked()
                {
                    acts.push(CardAct::Open);
                }
            }
            if sensitive {
                if ui
                    .menu_item(if shown {
                        crate::t!("home-hide-full")
                    } else {
                        crate::t!("home-show-full")
                    })
                    .icon(if shown { IconName::EyeOff } else { IconName::Eye })
                    .clicked()
                {
                    acts.push(CardAct::ToggleShow);
                }
            }
            ui.menu_separator();
            if ui
                .menu_item(crate::t!("home-edit"))
                .icon(IconName::Edit)
                .clicked()
            {
                acts.push(CardAct::Edit);
            }
            if ui
                .menu_item(crate::t!("home-delete"))
                .icon(IconName::Trash)
                .danger()
                .clicked()
            {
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
                self.toast(
                    ToastTone::Success,
                    crate::t!("home-copied-value"),
                    Some(v.name.clone()),
                );
            }
            CardAct::CopyName => {
                ui.copy_text(&v.name);
                self.toast(
                    ToastTone::Success,
                    crate::t!("home-copied-name"),
                    Some(v.name.clone()),
                );
            }
            CardAct::CopyKv => {
                let text = format!("{}={}", v.name, v.value);
                ui.copy_text(text);
                self.toast(
                    ToastTone::Success,
                    crate::t!("home-copied-kv"),
                    Some(v.name.clone()),
                );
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
                    let expanded = PathCache::expand_for(&self.snap, v.scope, &v.value);
                    platform::open_path(Path::new(&expanded))
                };
                if let Err(e) = result {
                    self.toast(
                        ToastTone::Danger,
                        crate::t!("home-open-failed"),
                        Some(format!("{e:#}")),
                    );
                }
            }
            CardAct::Edit => self.open_editor(v),
            CardAct::Delete => self.ask_delete(v.scope, &v.name),
        }
    }

    pub(crate) fn open_new_editor(&mut self, scope: Scope) {
        self.var_editor = Some(VarEditor {
            original: None,
            base_value: None,
            base_disabled: false,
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
            base_value: (!v.disabled).then(|| v.value.clone()),
            base_disabled: v.disabled,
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
        let mut change = Change::new(crate::t!("home-var-deleted", name = name))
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
            ui.alert(crate::t!("home-uac-alert"))
                .warning()
                .icon(IconName::Shield);
        }
        if let Some(err) = ed.error.clone() {
            ui.alert(&err).danger().icon(IconName::Error);
        }
        ui.column().w_fill().gap(12).children(|ui| {
                let label = if ed.enabled {
                    crate::t!("home-enabled-label")
                } else {
                    crate::t!("home-disabled-label")
                };
                ui.switch(&mut ed.enabled, label);

                ui.field(crate::t!("home-quick-input"))
                    .description(crate::t!("home-quick-input-desc"))
                    .children(|ui| {
                    ui.row().w_fill().gap(8).children(|ui| {
                        let submitted = ui.text_input(&mut ed.kv).placeholder("KEY=VALUE").mono().submitted();
                        if ui.button(crate::t!("home-parse")).small().clicked() || submitted {
                            if let Some((k, v)) = logic::parse_kv(&ed.kv) {
                                ed.name = k;
                                ed.value = v;
                                ed.kv.clear();
                                ed.error = None;
                            } else if !ed.kv.trim().is_empty() {
                                ed.error = Some(crate::t!("home-parse-error").into());
                            }
                        }
                    });
                });

                ui.field(crate::t!("home-field-name")).required().children(|ui| {
                    let mut inp = ui
                        .text_input(&mut ed.name)
                        .placeholder(crate::t!("home-name-placeholder"))
                        .mono();
                    if ed.original.is_none() {
                        inp = inp.autofocus();
                    }
                    drop(inp);
                });

                ui.field(crate::t!("home-field-value")).required().children(|ui| {
                    let sensitive = self.data.settings.is_sensitive(&ed.name);
                    let mut area = ui
                        .textarea(&mut ed.value)
                        .mono()
                        .max_rows(8)
                        .placeholder(crate::t!("home-value-placeholder"));
                    if sensitive {
                        area = area.password().revealable();
                    }
                    drop(area);
                });

                let name = ed.name.trim().to_string();
                if !name.is_empty() && !is_path_list_var(&name, &ed.value) {
                    ui.separator();
                    ui.text(crate::t!("home-alternatives")).font_semibold();
                    let alts = logic::alternatives(&self.data, ed.scope, &name).to_vec();
                    let mut act: Option<AltAct> = None;
                    ui.row().w_fill().gap(6).children(|ui| {
                        ui.text_input(&mut ed.alt_value)
                            .placeholder(crate::t!("home-alt-placeholder"))
                            .mono();
                        ui.text_input(&mut ed.alt_note)
                            .placeholder(crate::t!("home-note-optional"))
                            .w(140);
                        if ui
                            .button(crate::t!("home-add"))
                            .small()
                            .icon(IconName::Plus)
                            .clicked()
                        {
                            act = Some(AltAct::Add);
                        }
                    });
                    if alts.is_empty() {
                        ui.text(crate::t!("home-alt-empty"))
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
                                                ui.badge(crate::t!("home-current")).primary();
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
                                                        .placeholder(crate::t!("home-note"))
                                                        .autofocus()
                                                        .submitted();
                                                    if submitted
                                                        || ui
                                                            .button(crate::t!("home-save"))
                                                            .small()
                                                            .primary()
                                                            .clicked()
                                                    {
                                                        act = Some(AltAct::SaveNote);
                                                    }
                                                    if ui
                                                        .button(crate::t!("home-cancel"))
                                                        .small()
                                                        .clicked()
                                                    {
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
                                                    .tooltip(crate::t!("home-use-value"))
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
                                                    .tooltip(crate::t!("home-edit-note"))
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
                                                    .tooltip(crate::t!("home-delete-alt"))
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
        ui.separator();
        let mut save = false;
        let mut cancel = false;
        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if ui.button(crate::t!("home-cancel")).clicked() {
                cancel = true;
            }
            if ui
                .button(crate::t!("home-save"))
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
            let target_is_different = ed
                .original
                .as_ref()
                .is_none_or(|o| !o.eq_ignore_ascii_case(&name));
            let target_exists = self.snap.has_any_reg_value(ed.scope, &name)
                || self
                    .data
                    .disabled
                    .get(ed.scope)
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case(&name));
            let external_modified = !target_is_different
                && !ed.base_disabled
                && ed.base_value.as_deref()
                    != self.snap.find(ed.scope, &name).map(|v| v.value.as_str());
            if name.is_empty() || ed.value.is_empty() {
                let msg = crate::t!("home-incomplete");
                ed.error = Some(msg.into());
                self.toast(ToastTone::Warning, msg, None);
            } else if let Err(e) = validate_name(&name).and_then(|()| validate_value(&ed.value)) {
                ed.error = Some(format!("{e:#}"));
            } else if target_is_different && target_exists {
                self.pending_overwrite = Some(OverwriteKind::NameExists);
                self.pending_effects.push(Effect::OpenDialog("overwrite-var"));
            } else if external_modified {
                self.pending_overwrite = Some(OverwriteKind::ExternalModified);
                self.pending_effects.push(Effect::OpenDialog("overwrite-var"));
            } else {
                ed.error = None;
                do_save = true;
            }
        }
        if let Some(kind) = self.pending_overwrite {
            let name = ed.name.trim().to_string();
            let (title, desc) = match kind {
                OverwriteKind::NameExists => (
                    crate::t!("home-var-exists"),
                    crate::t!("home-var-exists-desc", name = name),
                ),
                OverwriteKind::ExternalModified => (
                    crate::t!("home-var-changed-externally"),
                    crate::t!("home-var-changed-externally-desc", name = name),
                ),
            };
            let confirmed = ui
                .alert_dialog("overwrite-var", title)
                .description(desc)
                .confirm(crate::t!("home-overwrite"))
                .cancel(crate::t!("home-cancel"))
                .confirmed();
            if confirmed {
                self.pending_overwrite = None;
                ed.error = None;
                do_save = true;
            } else if ui.dialog_dismissed("overwrite-var") {
                self.pending_overwrite = None;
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
                    self.toast(ToastTone::Warning, crate::t!("home-alt-required"), None);
                    return;
                }
                let note = ed.alt_note.trim().to_string();
                logic::add_alternative(&mut self.data, ed.scope, name, &v, Some(note.as_str()));
                self.save_store();
                ed.alt_value.clear();
                ed.alt_note.clear();
                self.toast(ToastTone::Success, crate::t!("home-alt-added"), None);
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
                self.toast(ToastTone::Success, crate::t!("home-alt-deleted"), None);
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
                    let msg = if note.is_empty() {
                        crate::t!("home-note-deleted")
                    } else {
                        crate::t!("home-note-updated")
                    };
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
        let msg = match (is_edit, enabled) {
            (true, true) => crate::t!("home-var-updated", name = &name),
            (true, false) => crate::t!("home-var-updated-disabled", name = &name),
            (false, true) => crate::t!("home-var-added", name = &name),
            (false, false) => crate::t!("home-var-added-disabled", name = &name),
        };
        let orig_expand = original
            .as_ref()
            .and_then(|o| self.snap.find(scope, o))
            .or_else(|| self.snap.find(scope, &name))
            .filter(|r| r.expand)
            .map(|_| true);
        let mut ops: Vec<EnvOp> = Vec::new();
        if renamed {
            if let Some(old) = &original {
                if let Some(cur) = self.snap.find(scope, old) {
                    ops.push(EnvOp::delete(cur.name.clone()));
                }
            }
        }
        if enabled {
            ops.push(EnvOp::set_with_expand(name.clone(), value.clone(), orig_expand));
        } else if let Some(cur) = self.snap.find(scope, &name) {
            if !ops.iter().any(|op| matches!(op, EnvOp::Delete { name: n } if n.eq_ignore_ascii_case(&cur.name))) {
                ops.push(EnvOp::delete(cur.name.clone()));
            }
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
                logic::set_disabled(data, scope, &n2, v2);
            }
        });
        self.submit(change);
    }

    fn var_editor_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(mut ed) = self.var_editor.take() else {
            return;
        };
        let action = if ed.original.is_some() {
            crate::t!("home-edit-var")
        } else {
            crate::t!("home-add-var")
        };
        let heading = crate::t!("home-dialog-title", action = action, scope = ed.scope.label());
        ui.dialog("var-editor")
            .title(heading)
            .children(|ui| {
                self.var_editor_body(ui, &mut ed);
            });
        let keep = (ui.is_dialog_open("var-editor") || self.pending_open("var-editor"))
            && !self.pending_close("var-editor")
            && !ui.dialog_dismissed("var-editor");
        if keep {
            self.var_editor = Some(ed);
        } else {
            self.pending_overwrite = None;
        }
    }

    // ------------------------------------------------------------ 对话框

    pub(crate) fn home_dialogs(&mut self, ui: &mut Ui<'_>) {
        self.var_editor_sheet(ui);

        if let Some((scope, name)) = self.pending_delete.clone() {
            let confirmed = ui
                .alert_dialog("delete-var", crate::t!("home-confirm-delete"))
                .description(crate::t!("home-delete-var-desc", name = &name))
                .confirm(crate::t!("home-delete"))
                .cancel(crate::t!("home-cancel"))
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

        if let Some((scope, name, disabled, value)) = self.pending_path_conflict.clone() {
            let confirmed = ui
                .alert_dialog(
                    "path-external-conflict",
                    crate::t!("home-path-changed-externally"),
                )
                .description(crate::t!("home-path-changed-externally-desc", name = &name))
                .confirm(crate::t!("home-overwrite"))
                .cancel(crate::t!("home-cancel"))
                .confirmed();
            if confirmed {
                self.pending_path_conflict = None;
                self.submit_path_value(scope, &name, disabled, value, true);
            } else if ui.dialog_dismissed("path-external-conflict")
                || (!ui.is_dialog_open("path-external-conflict")
                    && !self.pending_open("path-external-conflict"))
            {
                self.pending_path_conflict = None;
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
        ui.dialog("path-check")
            .title(crate::t!("home-check-result"))
            .children(|ui| {
                ui.text(crate::t!("home-var-label", name = &st.name))
                    .font_semibold();
                if st.dup_removed > 0 {
                    ui.text(crate::t!("home-dup-removed", count = st.dup_removed))
                        .text_color(t.accent);
                }
                ui.text(crate::t!("home-missing-found", count = st.missing.len()))
                    .font_semibold()
                    .text_color(t.danger);
                let total = st.missing.len();
                let sel = st.missing.iter().filter(|m| m.selected).count();
                let mut all = sel == total && total > 0;
                let was_all = all;
                ui.checkbox(
                    &mut all,
                    crate::t!("home-select-all", selected = sel, total = total),
                )
                .indeterminate(sel > 0 && sel < total);
                if all != was_all {
                    for m in &mut st.missing {
                        m.selected = all;
                    }
                }
                ui.scroll().w_fill().h(200.0).bordered().rounded(t.radius).p(8).children(|ui| {
                    ui.column().w_fill().gap(6).children(|ui| {
                        for m in &mut st.missing {
                            ui.checkbox(&mut m.selected, &m.path);
                        }
                    });
                });
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button(crate::t!("home-keep")).clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(crate::t!("home-delete-selected"))
                        .danger()
                        .icon(IconName::Trash)
                        .clicked()
                    {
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
                self.toast(ToastTone::Info, crate::t!("home-none-deleted-paths"), None);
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
                    crate::t!("home-paths-deleted", count = count),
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
        ui.dialog("path-diff")
            .title(crate::t!("home-confirm-save"))
            .children(|ui| {
                ui.text(crate::t!(
                    "home-diff-summary",
                    name = &st.name,
                    added = st.added,
                    removed = st.removed
                ))
                .muted()
                .text_sm();
                ui.scroll()
                    .w_fill()
                    .h(220.0)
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
                    if ui.button(crate::t!("home-cancel")).clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(crate::t!("home-confirm-save-btn"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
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
                self.toast(ToastTone::Warning, crate::t!("home-path-empty-save"), None);
                close = true;
            } else {
                self.try_submit_path_value(st.scope, &st.name, st.disabled, value, true);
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
        ui.dialog("global-check")
            .title(crate::t!("home-check-result"))
            .children(|ui| {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.badge(crate::t!("home-total-paths", count = st.check.total));
                    ui.badge(crate::t!("home-exist-paths", count = st.check.exist))
                        .success();
                    ui.badge(crate::t!(
                        "home-missing-paths",
                        count = st.check.missing.len()
                    ))
                    .danger();
                });
                if st.check.missing.is_empty() {
                    ui.text(crate::t!("home-no-missing")).text_color(t.success);
                } else {
                    let total = st.check.missing.len();
                    let sel = st.check.missing.iter().filter(|c| c.selected).count();
                    let mut all = sel == total && total > 0;
                    let was_all = all;
                    ui.checkbox(
                        &mut all,
                        crate::t!("home-select-all", selected = sel, total = total),
                    )
                    .indeterminate(sel > 0 && sel < total);
                    if all != was_all {
                        for c in &mut st.check.missing {
                            c.selected = all;
                        }
                    }
                    ui.scroll()
                        .w_fill()
                        .h(220.0)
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
                                        CheckItem::PathItem { name, item, .. } => {
                                            format!("[{}] {}: {}", c.scope.label(), name, item)
                                        }
                                    };
                                    ui.checkbox(&mut c.selected, label);
                                }
                            });
                        });
                }
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button(crate::t!("home-close")).clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(crate::t!("home-delete-selected"))
                        .danger()
                        .icon(IconName::Trash)
                        .clicked()
                    {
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
                self.toast(ToastTone::Info, crate::t!("home-nothing-selected"), None);
            } else {
                let r = logic::removal_ops(&self.snap, &selected);
                let mut parts = Vec::new();
                if r.vars > 0 {
                    parts.push(crate::t!("home-part-vars", count = r.vars));
                }
                if r.items > 0 {
                    parts.push(crate::t!("home-part-paths", count = r.items));
                }
                if !r.skipped.is_empty() {
                    self.toast(
                        ToastTone::Warning,
                        crate::t!("home-skipped-empty"),
                        Some(r.skipped.join(", ")),
                    );
                }
                if r.system.is_empty() && r.user.is_empty() {
                    if r.skipped.is_empty() {
                        self.toast(ToastTone::Info, crate::t!("home-nothing-deleted"), None);
                    }
                    close = true;
                } else {
                    let msg =
                        crate::t!("home-deleted-summary", parts = parts.join(", "));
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
