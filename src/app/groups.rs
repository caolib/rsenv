//! 变量组与方案。

use std::collections::BTreeMap;

use cpui::{FontWeight, IconName, Ui};

use crate::app::highlight;
use crate::app::logic;
use crate::app::ops::{Change, Effect};
use crate::app::{Cmd, RsenvApp, ToastTone};
use crate::core::model::{EnvOp, Group, Scheme, Scope, new_id};

#[derive(Clone, Debug)]
pub struct GroupDraft {
    pub id: Option<String>,
    pub name: String,
    pub scope: Scope,
    pub variables: Vec<String>,
    pub var_input: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SchemeDraft {
    pub group_id: String,
    pub id: Option<String>,
    pub name: String,
    pub values: Vec<(String, String)>,
    pub error: Option<String>,
}

enum GroupAct {
    EditGroup,
    DeleteGroup,
    AddScheme,
    EditScheme(String),
    CopyScheme(String),
    DeleteScheme(String),
    ApplyScheme(String),
}

/// 不区分大小写从方案中读取变量值。
pub(crate) fn scheme_value<'a>(s: &'a Scheme, var: &str) -> Option<&'a str> {
    if let Some(v) = s.values.get(var) {
        return Some(v.as_str());
    }
    s.values
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(var))
        .map(|(_, v)| v.as_str())
}

/// 仅保留仍属于 `g.variables` 的方案键值对，并将键名与 `g.variables` 对齐。
pub(crate) fn prune_group_schemes(g: &mut Group) {
    for s in &mut g.schemes {
        let mut cleaned = BTreeMap::new();
        for var in &g.variables {
            if let Some(val) = scheme_value(s, var) {
                cleaned.insert(var.clone(), val.to_string());
            }
        }
        s.values = cleaned;
    }
}

impl RsenvApp {
    pub(crate) fn groups_page(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let groups = self.data.groups.clone();
        let q = self.group_query.trim().to_lowercase();
        let filtered: Vec<Group> = groups
            .iter()
            .filter(|g| {
                q.is_empty()
                    || g.name.to_lowercase().contains(&q)
                    || g.variables.iter().any(|v| v.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        let mut add = false;
        let mut clear = false;
        ui.scroll().fill().p(20).children(|ui| {
            ui.column().w_fill().gap(12).children(|ui| {
                if groups.is_empty() {
                    ui.empty(crate::t!("groups-empty-title"))
                        .icon(IconName::Layers)
                        .description(crate::t!("groups-empty-desc"))
                        .children(|ui| {
                            if ui.button(crate::t!("groups-new")).icon(IconName::Plus).clicked() {
                                add = true;
                            }
                        });
                } else if filtered.is_empty() {
                    ui.empty(crate::t!("groups-no-match"))
                        .icon(IconName::Search)
                        .description(crate::t!("groups-no-match-desc"))
                        .children(|ui| {
                            if ui.button(crate::t!("groups-clear-search")).clicked() {
                                clear = true;
                            }
                        });
                } else {
                    ui.column().w_fill().gap(12).children(|ui| {
                        for g in &filtered {
                            ui.key(&g.id, |ui| {
                                self.group_card(ui, g, t);
                            });
                        }
                    });
                }
            });
        });
        if clear {
            self.group_query.clear();
        }
        if add {
            self.open_new_group();
        }
    }

    fn group_card(&mut self, ui: &mut Ui<'_>, g: &Group, t: cpui::Theme) {
        let mut acts: Vec<GroupAct> = Vec::new();
        let q = self.group_query.trim().to_string();
        let q_lower = q.to_lowercase();
        ui.column()
            .w_fill()
            .gap(8)
            .p(12)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    let name_el = highlight::rich(ui, &g.name, &q, false, Some(FontWeight::SEMIBOLD));
                    drop(name_el);
                    match g.scope {
                        Scope::System => {
                            ui.badge(crate::t!("groups-system")).warning();
                        }
                        Scope::User => {
                            ui.badge(crate::t!("groups-user")).primary();
                        }
                    }
                    ui.badge(crate::t!("groups-var-count", count = g.variables.len()));
                    ui.spacer();
                    if ui.button(crate::t!("groups-edit")).icon(IconName::Edit).small().clicked() {
                        acts.push(GroupAct::EditGroup);
                    }
                    if ui.button(crate::t!("groups-delete")).icon(IconName::Trash).small().clicked() {
                        acts.push(GroupAct::DeleteGroup);
                    }
                });
                if !g.variables.is_empty() {
                    ui.flow().w_fill().gap(6).children(|ui| {
                        for v in &g.variables {
                            if !q_lower.is_empty() && v.to_lowercase().contains(&q_lower) {
                                // 命中时用自绘标签承载富文本高亮，样式与 Neutral badge 一致
                                ui.row()
                                    .px(8)
                                    .py(2)
                                    .bg(t.muted)
                                    .rounded(9999)
                                    .children(|ui| {
                                        let el = highlight::rich(ui, v, &q, false, None).text_sm();
                                        drop(el);
                                    });
                            } else {
                                ui.badge(v).tone(cpui::Tone::Neutral);
                            }
                        }
                    });
                }
                ui.separator();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(crate::t!("groups-schemes")).text_sm().muted();
                    ui.spacer();
                    if ui
                        .button(crate::t!("groups-add-scheme"))
                        .icon(IconName::Plus)
                        .small()
                        .clicked()
                    {
                        acts.push(GroupAct::AddScheme);
                    }
                });
                if g.schemes.is_empty() {
                    ui.text(crate::t!("groups-no-schemes")).text_sm().muted();
                } else {
                    ui.column().w_fill().gap(6).children(|ui| {
                        for s in &g.schemes {
                            let active = g.active_scheme_id.as_deref() == Some(s.id.as_str());
                            ui.key(&s.id, |ui| {
                                ui.row()
                                    .w_fill()
                                    .gap(6)
                                    .items_center()
                                    .p(8)
                                    .bg(t.background)
                                    .border(1, if active { t.accent } else { t.border })
                                    .rounded(t.radius)
                                    .children(|ui| {
                                        if active {
                                            ui.badge(crate::t!("groups-active")).success();
                                        }
                                        ui.text(&s.name).font_medium();
                                        let n = g
                                            .variables
                                            .iter()
                                            .filter(|v| {
                                                scheme_value(s, v).is_some_and(|val| !val.is_empty())
                                            })
                                            .count();
                                        ui.text(crate::t!("groups-var-count", count = n)).text_sm().muted();
                                        ui.spacer();
                                        if ui
                                            .button(crate::t!("groups-apply"))
                                            .small()
                                            .icon(IconName::Check)
                                            .disabled(active)
                                            .clicked()
                                        {
                                            acts.push(GroupAct::ApplyScheme(s.id.clone()));
                                        }
                                        if ui.button(crate::t!("groups-edit")).small().icon(IconName::Edit).clicked() {
                                            acts.push(GroupAct::EditScheme(s.id.clone()));
                                        }
                                        if ui.button(crate::t!("groups-copy")).small().icon(IconName::Copy).clicked() {
                                            acts.push(GroupAct::CopyScheme(s.id.clone()));
                                        }
                                        if ui
                                            .button(crate::t!("groups-delete"))
                                            .small()
                                            .icon(IconName::Trash)
                                            .clicked()
                                        {
                                            acts.push(GroupAct::DeleteScheme(s.id.clone()));
                                        }
                                    });
                            });
                        }
                    });
                }
            });
        for a in acts {
            self.handle_group_act(g, a);
        }
    }

    fn handle_group_act(&mut self, g: &Group, act: GroupAct) {
        match act {
            GroupAct::EditGroup => self.open_edit_group(g),
            GroupAct::DeleteGroup => {
                self.pending_delete_group = Some(g.id.clone());
                self.pending_effects.push(Effect::OpenDialog("delete-group"));
            }
            GroupAct::AddScheme => self.open_new_scheme(g),
            GroupAct::EditScheme(id) => {
                if let Some(s) = g.schemes.iter().find(|s| s.id == id) {
                    self.open_edit_scheme(g, s);
                }
            }
            GroupAct::CopyScheme(id) => {
                if let Some(s) = g.schemes.iter().find(|s| s.id == id) {
                    let name = logic::copy_name(&s.name, |n| g.schemes.iter().any(|x| x.name == n));
                    let copy = Scheme {
                        id: new_id(),
                        name: name.clone(),
                        values: s.values.clone(),
                    };
                    if let Some(target) = self.data.groups.iter_mut().find(|x| x.id == g.id) {
                        target.schemes.push(copy);
                    }
                    self.save_store();
                    self.toast(
                        ToastTone::Success,
                        crate::t!("groups-scheme-copied", name = name.as_str()),
                        None,
                    );
                }
            }
            GroupAct::DeleteScheme(id) => {
                self.pending_delete_scheme = Some((g.id.clone(), id));
                self.pending_effects.push(Effect::OpenDialog("delete-scheme"));
            }
            GroupAct::ApplyScheme(id) => {
                if let Some(s) = g.schemes.iter().find(|s| s.id == id) {
                    self.apply_scheme(g, s, false);
                }
            }
        }
    }

    fn apply_scheme(&mut self, g: &Group, s: &Scheme, save_scheme: bool) -> bool {
        let mut ops: Vec<EnvOp> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for var in &g.variables {
            let Some(val) = scheme_value(s, var).filter(|v| !v.is_empty()) else {
                continue;
            };
            if let Err(e) = crate::core::registry::validate_name(var)
                .and_then(|()| crate::core::registry::validate_value(val))
            {
                self.toast(ToastTone::Danger, crate::t!("app-op-failed"), Some(format!("{e:#}")));
                return false;
            }
            let expand = self
                .snap
                .find(g.scope, var)
                .filter(|r| r.expand)
                .map(|_| true);
            ops.push(EnvOp::set_with_expand(var.clone(), val.to_string(), expand));
            names.push(var.clone());
        }
        let gid = g.id.clone();
        let sid = s.id.clone();
        let scope = g.scope;
        let updated_scheme = save_scheme.then(|| s.clone());
        let msg = crate::t!("groups-switched", group = g.name.as_str(), scheme = s.name.as_str());
        let mut change = Change::new(msg);
        if save_scheme {
            change = change.effect(Effect::CloseDialog("scheme-sheet"));
        }
        if !ops.is_empty() {
            change = change.ops(scope, ops);
        }
        change = change.update(move |data| {
            if let Some(target) = data.groups.iter_mut().find(|x| x.id == gid) {
                if let Some(sc) = updated_scheme {
                    if let Some(existing) = target.schemes.iter_mut().find(|x| x.id == sc.id) {
                        *existing = sc;
                    } else {
                        target.schemes.push(sc);
                    }
                }
                target.active_scheme_id = Some(sid.clone());
            }
            for n in &names {
                logic::remove_disabled(data, scope, n);
            }
        });
        self.submit(change)
    }

    pub(crate) fn open_new_group(&mut self) {
        self.group_draft = Some(GroupDraft {
            id: None,
            name: String::new(),
            scope: Scope::User,
            variables: Vec::new(),
            var_input: String::new(),
            error: None,
        });
        self.pending_effects.push(Effect::OpenDialog("group-sheet"));
    }

    pub(crate) fn open_edit_group(&mut self, g: &Group) {
        self.group_draft = Some(GroupDraft {
            id: Some(g.id.clone()),
            name: g.name.clone(),
            scope: g.scope,
            variables: g.variables.clone(),
            var_input: String::new(),
            error: None,
        });
        self.pending_effects.push(Effect::OpenDialog("group-sheet"));
    }

    fn open_new_scheme(&mut self, g: &Group) {
        let values = g
            .variables
            .iter()
            .map(|v| {
                let cur = self.snap.find(g.scope, v).map(|r| r.value.clone());
                (v.clone(), cur.unwrap_or_default())
            })
            .collect();
        self.scheme_draft = Some(SchemeDraft {
            group_id: g.id.clone(),
            id: None,
            name: String::new(),
            values,
            error: None,
        });
        self.pending_effects.push(Effect::OpenDialog("scheme-sheet"));
    }

    pub(crate) fn open_edit_scheme(&mut self, g: &Group, s: &Scheme) {
        let values = g
            .variables
            .iter()
            .map(|v| (v.clone(), scheme_value(s, v).unwrap_or_default().to_string()))
            .collect();
        self.scheme_draft = Some(SchemeDraft {
            group_id: g.id.clone(),
            id: Some(s.id.clone()),
            name: s.name.clone(),
            values,
            error: None,
        });
        self.pending_effects.push(Effect::OpenDialog("scheme-sheet"));
    }

    // ------------------------------------------------------------ 变量组抽屉

    fn group_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(mut dr) = self.group_draft.take() else {
            return;
        };
        let title = if dr.id.is_some() {
            crate::t!("groups-title-edit")
        } else {
            crate::t!("groups-title-new")
        };
        ui.dialog("group-sheet")
            .title(title)
            .children(|ui| {
                self.group_body(ui, &mut dr);
            });
        let keep = (ui.is_dialog_open("group-sheet") || self.pending_open("group-sheet"))
            && !self.pending_close("group-sheet")
            && !ui.dialog_dismissed("group-sheet");
        if keep {
            self.group_draft = Some(dr);
        }
    }

    fn group_body(&mut self, ui: &mut Ui<'_>, dr: &mut GroupDraft) {
        let busy = self.tasks.applying;
        if let Some(err) = dr.error.clone() {
            ui.alert(&err).danger().icon(IconName::Error);
        }
        ui.column().w_fill().gap(12).children(|ui| {
                ui.field(crate::t!("groups-field-name")).required().children(|ui| {
                    ui.text_input(&mut dr.name).placeholder(crate::t!("groups-name-placeholder"));
                });
                ui.field(crate::t!("groups-field-scope")).children(|ui| {
                    ui.radio_group(&mut dr.scope).horizontal().children(|g| {
                        g.item(Scope::User, crate::t!("groups-user"));
                        g.item(Scope::System, crate::t!("groups-system"));
                    });
                });
                ui.field(crate::t!("groups-field-vars"))
                    .description(crate::t!("groups-vars-desc"))
                    .children(|ui| {
                        let submitted = ui
                            .text_input(&mut dr.var_input)
                            .placeholder(crate::t!("groups-var-placeholder"))
                            .mono()
                            .submitted();
                        let query = dr.var_input.trim().to_lowercase();
                        if !query.is_empty() {
                            let mut matches: Vec<String> = logic::merged_vars(&self.snap, &self.data, dr.scope)
                                .into_iter()
                                .map(|v| v.name)
                                .filter(|n| {
                                    n.to_lowercase().contains(&query)
                                        && !dr.variables.iter().any(|x| x.eq_ignore_ascii_case(n))
                                })
                                .collect();
                            matches.sort_by_key(|n| (!n.to_lowercase().starts_with(&query), n.to_lowercase()));
                            matches.truncate(12);
                            if !matches.is_empty() {
                                let mut pick: Option<String> = None;
                                ui.flow().w_fill().gap(6).mt(4).children(|ui| {
                                    for name in &matches {
                                        if ui.button(name).small().ghost().clicked() {
                                            pick = Some(name.clone());
                                        }
                                    }
                                });
                                if let Some(name) = pick {
                                    self.group_add_var(dr, Some(&name));
                                }
                            }
                        }
                        let mut add_clicked = false;
                        let mut add_all_clicked = false;
                        ui.row().w_fill().gap(8).mt(4).children(|ui| {
                            if ui
                                .button(crate::t!("groups-add"))
                                .icon(IconName::Plus)
                                .small()
                                .clicked()
                            {
                                add_clicked = true;
                            }
                            if ui.button(crate::t!("groups-add-all")).small().clicked() {
                                add_all_clicked = true;
                            }
                        });
                        if submitted {
                            add_clicked = true;
                        }
                        if add_clicked {
                            self.group_add_var(dr, None);
                        }
                        if add_all_clicked {
                            let names: Vec<String> = self
                                .snap
                                .vars(dr.scope)
                                .iter()
                                .map(|v| v.name.clone())
                                .collect();
                            for n in names {
                                if !dr.variables.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                                    dr.variables.push(n);
                                }
                            }
                        }
                        let mut remove: Option<usize> = None;
                        ui.flow().w_fill().gap(6).mt(6).children(|ui| {
                            for (i, v) in dr.variables.iter().enumerate() {
                                ui.key(i, |ui| {
                                    if ui.badge(v).closable().closed() {
                                        remove = Some(i);
                                    }
                                });
                            }
                        });
                        if let Some(i) = remove {
                            dr.variables.remove(i);
                        }
                    });
        });
        ui.separator();
        let mut save = false;
        let mut cancel = false;
        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if ui.button(crate::t!("groups-cancel")).clicked() {
                cancel = true;
            }
            if ui
                .button(crate::t!("common-save"))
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
            ui.close_dialog("group-sheet");
            return;
        }
        if save {
            let name = dr.name.trim().to_string();
            if name.is_empty() {
                dr.error = Some(crate::t!("groups-error-name").into());
            } else if dr.variables.is_empty() {
                dr.error = Some(crate::t!("groups-error-vars").into());
            } else {
                dr.error = None;
                if let Some(id) = &dr.id {
                    if let Some(g) = self.data.groups.iter_mut().find(|g| &g.id == id) {
                        let scope_changed = g.scope != dr.scope;
                        g.name = name.clone();
                        g.scope = dr.scope;
                        g.variables = dr.variables.clone();
                        if scope_changed {
                            g.active_scheme_id = None;
                        }
                        // 清理各方案中已从变量组移除的幽灵变量，避免切换方案时仍被静默写入
                        prune_group_schemes(g);
                    }
                } else {
                    self.data.groups.push(Group {
                        id: new_id(),
                        name: name.clone(),
                        scope: dr.scope,
                        variables: dr.variables.clone(),
                        schemes: Vec::new(),
                        active_scheme_id: None,
                    });
                }
                self.save_store();
                self.toast(
                    ToastTone::Success,
                    crate::t!("groups-saved", name = name.as_str()),
                    None,
                );
                ui.close_dialog("group-sheet");
            }
        }
    }

    fn group_add_var(&mut self, dr: &mut GroupDraft, name: Option<&str>) {
        let n = name.unwrap_or(dr.var_input.trim()).trim().to_string();
        if n.is_empty() {
            return;
        }
        if let Err(e) = crate::core::registry::validate_name(&n) {
            dr.error = Some(format!("{e:#}"));
            return;
        }
        if dr.variables.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
            self.toast(ToastTone::Warning, crate::t!("groups-var-exists"), Some(n));
            return;
        }
        dr.error = None;
        dr.variables.push(n);
        dr.var_input.clear();
    }

    // ------------------------------------------------------------ 方案抽屉

    fn scheme_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(mut dr) = self.scheme_draft.take() else {
            return;
        };
        let Some(group) = self.data.groups.iter().find(|g| g.id == dr.group_id).cloned() else {
            ui.close_dialog("scheme-sheet");
            return;
        };
        let title = if dr.id.is_some() {
            crate::t!("groups-scheme-title-edit")
        } else {
            crate::t!("groups-scheme-title-new")
        };
        ui.dialog("scheme-sheet")
            .title(crate::t!(
                "groups-scheme-sheet-title",
                action = title,
                group = group.name.as_str()
            ))
            .children(|ui| {
                self.scheme_body(ui, &group, &mut dr);
            });
        let keep = (ui.is_dialog_open("scheme-sheet") || self.pending_open("scheme-sheet"))
            && !self.pending_close("scheme-sheet")
            && !ui.dialog_dismissed("scheme-sheet");
        if keep {
            self.scheme_draft = Some(dr);
        }
    }

    fn scheme_body(&mut self, ui: &mut Ui<'_>, group: &Group, dr: &mut SchemeDraft) {
        let busy = self.tasks.applying;
        if let Some(err) = dr.error.clone() {
            ui.alert(&err).danger().icon(IconName::Error);
        }
        if group.scope == Scope::System && !self.is_admin {
            ui.alert(crate::t!("groups-uac-alert"))
                .warning()
                .icon(IconName::Shield);
        }
        ui.column().w_fill().gap(12).children(|ui| {
                ui.field(crate::t!("groups-field-scheme-name")).required().children(|ui| {
                    ui.text_input(&mut dr.name).placeholder(crate::t!("groups-scheme-placeholder"));
                });
                for (var, value) in dr.values.iter_mut() {
                    let sugg = self.value_suggestions(group.scope, var);
                    ui.field(var.clone())
                        .description(crate::t!("groups-leave-blank"))
                        .children(|ui| {
                            ui.text_input(value).mono().placeholder(crate::t!("groups-unchanged-placeholder"));
                            if !sugg.is_empty() {
                                let mut pick: Option<String> = None;
                                ui.flow().w_fill().gap(6).mt(4).children(|ui| {
                                    for (label, val) in &sugg {
                                        if ui.button(label).small().ghost().clicked() {
                                            pick = Some(val.clone());
                                        }
                                    }
                                });
                                if let Some(v) = pick {
                                    *value = v;
                                }
                            }
                        });
                }
        });
        ui.separator();
        let mut save = false;
        let mut cancel = false;
        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if ui.button(crate::t!("groups-cancel")).clicked() {
                cancel = true;
            }
            if ui
                .button(crate::t!("common-save"))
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
            ui.close_dialog("scheme-sheet");
            return;
        }
        if save {
            let name = dr.name.trim().to_string();
            if name.is_empty() {
                dr.error = Some(crate::t!("groups-error-scheme-name").into());
                return;
            }
            dr.error = None;
            let values: BTreeMap<String, String> = dr
                .values
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let gid = dr.group_id.clone();
            let active = group.active_scheme_id.clone();
            let was_active = dr.id.as_ref().is_some_and(|sid| active.as_deref() == Some(sid.as_str()));
            let saved_id = match &dr.id {
                Some(sid) => sid.clone(),
                None => {
                    let id = new_id();
                    dr.id = Some(id.clone());
                    id
                }
            };
            let scheme = Scheme {
                id: saved_id.clone(),
                name: name.clone(),
                values: values.clone(),
            };
            if was_active {
                // 已激活方案仅在注册表写入成功后才落盘，避免 UAC 取消或写入失败时本地与注册表分裂
                self.apply_scheme(group, &scheme, true);
            } else {
                if let Some(g) = self.data.groups.iter_mut().find(|g| g.id == gid) {
                    if let Some(s) = g.schemes.iter_mut().find(|s| s.id == saved_id) {
                        *s = scheme;
                    } else {
                        g.schemes.push(scheme);
                    }
                }
                self.save_store();
                ui.close_dialog("scheme-sheet");
                self.toast(
                    ToastTone::Success,
                    crate::t!("groups-scheme-saved", name = name.as_str()),
                    None,
                );
            }
        }
    }

    fn value_suggestions(&self, scope: Scope, var: &str) -> Vec<(String, String)> {
        let trunc = |s: &str| {
            if s.chars().count() > 40 {
                let cut: String = s.chars().take(40).collect();
                format!("{cut}…")
            } else {
                s.to_string()
            }
        };
        let alts = logic::alternatives(&self.data, scope, var);
        let mut out: Vec<(String, String)> = Vec::new();
        if let Some(cur) = self.snap.find(scope, var).map(|v| v.value.clone()) {
            let note = alts
                .iter()
                .find(|a| a.value == cur)
                .map(|a| a.note.clone())
                .unwrap_or_default();
            let value = trunc(&cur);
            let label = if note.is_empty() {
                crate::t!("groups-current-value", value = value.as_str())
            } else {
                crate::t!("groups-current-value-note", note = note.as_str(), value = value.as_str())
            };
            out.push((label, cur));
        }
        for a in alts {
            if out.iter().any(|(_, v)| *v == a.value) {
                continue;
            }
            let value = trunc(&a.value);
            let label = if a.note.is_empty() {
                value
            } else {
                crate::t!("groups-alt-value", note = a.note.as_str(), value = value.as_str())
            };
            out.push((label, a.value.clone()));
        }
        out
    }

    // ------------------------------------------------------------ 对话框

    pub(crate) fn groups_dialogs(&mut self, ui: &mut Ui<'_>) {
        self.group_sheet(ui);
        self.scheme_sheet(ui);

        if let Some(gid) = self.pending_delete_group.clone() {
            let name = self
                .data
                .groups
                .iter()
                .find(|g| g.id == gid)
                .map(|g| g.name.clone())
                .unwrap_or_default();
            let confirmed = ui
                .alert_dialog("delete-group", crate::t!("groups-delete-group-title"))
                .description(crate::t!("groups-delete-group-desc", name = name.as_str()))
                .confirm(crate::t!("groups-delete"))
                .cancel(crate::t!("groups-cancel"))
                .danger()
                .confirmed();
            if confirmed {
                self.pending_delete_group = None;
                self.data.groups.retain(|g| g.id != gid);
                self.save_store();
                self.toast(
                    ToastTone::Success,
                    crate::t!("groups-group-deleted", name = name.as_str()),
                    None,
                );
            } else if ui.dialog_dismissed("delete-group") {
                self.pending_delete_group = None;
            } else if !ui.is_dialog_open("delete-group") && !self.pending_open("delete-group") {
                self.pending_delete_group = None;
            }
        }

        if let Some((gid, sid)) = self.pending_delete_scheme.clone() {
            let confirmed = ui
                .alert_dialog("delete-scheme", crate::t!("groups-delete-scheme-title"))
                .description(crate::t!("groups-delete-scheme-desc"))
                .confirm(crate::t!("groups-delete"))
                .cancel(crate::t!("groups-cancel"))
                .danger()
                .confirmed();
            if confirmed {
                self.pending_delete_scheme = None;
                if let Some(g) = self.data.groups.iter_mut().find(|g| g.id == gid) {
                    g.schemes.retain(|s| s.id != sid);
                    if g.active_scheme_id.as_deref() == Some(sid.as_str()) {
                        g.active_scheme_id = None;
                    }
                }
                self.save_store();
                self.toast(ToastTone::Success, crate::t!("groups-scheme-deleted"), None);
            } else if ui.dialog_dismissed("delete-scheme") {
                self.pending_delete_scheme = None;
            } else if !ui.is_dialog_open("delete-scheme") && !self.pending_open("delete-scheme") {
                self.pending_delete_scheme = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_removes_ghost_vars_and_normalizes_case() {
        let mut g = Group {
            id: "g1".into(),
            name: "Dev".into(),
            scope: Scope::User,
            variables: vec!["JAVA_HOME".into()],
            schemes: vec![Scheme {
                id: "s1".into(),
                name: "JDK21".into(),
                values: [
                    ("java_home".into(), r"C:\jdk21".into()),
                    ("REMOVED_VAR".into(), "ghost".into()),
                ]
                .into_iter()
                .collect(),
            }],
            active_scheme_id: Some("s1".into()),
        };
        assert_eq!(scheme_value(&g.schemes[0], "JAVA_HOME"), Some(r"C:\jdk21"));
        prune_group_schemes(&mut g);
        assert_eq!(g.schemes[0].values.len(), 1);
        assert_eq!(g.schemes[0].values.get("JAVA_HOME").map(String::as_str), Some(r"C:\jdk21"));
        assert!(!g.schemes[0].values.contains_key("REMOVED_VAR"));
    }
}
