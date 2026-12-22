//! 变量组与方案。

use std::collections::BTreeMap;

use cpui::{IconName, Ui};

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
                    ui.empty("暂无变量组")
                        .icon(IconName::Layers)
                        .description("将一组相关的环境变量保存为变量组，可在不同方案间快速切换")
                        .children(|ui| {
                            if ui.button("立即创建").icon(IconName::Plus).clicked() {
                                add = true;
                            }
                        });
                } else if filtered.is_empty() {
                    ui.empty("未找到匹配的变量组")
                        .icon(IconName::Search)
                        .description("换个关键词试试")
                        .children(|ui| {
                            if ui.button("清除搜索").clicked() {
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
        ui.column()
            .w_fill()
            .gap(8)
            .p(12)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(&g.name).font_semibold();
                    match g.scope {
                        Scope::System => {
                            ui.badge("系统").warning();
                        }
                        Scope::User => {
                            ui.badge("用户").primary();
                        }
                    }
                    ui.badge(format!("{} 个变量", g.variables.len()));
                    ui.spacer();
                    if ui.button("编辑").icon(IconName::Edit).small().clicked() {
                        acts.push(GroupAct::EditGroup);
                    }
                    if ui.button("删除").icon(IconName::Trash).small().clicked() {
                        acts.push(GroupAct::DeleteGroup);
                    }
                });
                if !g.variables.is_empty() {
                    ui.flow().w_fill().gap(6).children(|ui| {
                        for v in &g.variables {
                            ui.badge(v).tone(cpui::Tone::Neutral);
                        }
                    });
                }
                ui.separator();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text("方案列表：").text_sm().muted();
                    ui.spacer();
                    if ui
                        .button("添加方案")
                        .icon(IconName::Plus)
                        .small()
                        .clicked()
                    {
                        acts.push(GroupAct::AddScheme);
                    }
                });
                if g.schemes.is_empty() {
                    ui.text("还没有方案哦").text_sm().muted();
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
                                            ui.badge("当前").success();
                                        }
                                        ui.text(&s.name).font_medium();
                                        let n = s.values.values().filter(|v| !v.is_empty()).count();
                                        ui.text(format!("{n} 个变量")).text_sm().muted();
                                        ui.spacer();
                                        if ui
                                            .button("应用")
                                            .small()
                                            .icon(IconName::Check)
                                            .disabled(active)
                                            .clicked()
                                        {
                                            acts.push(GroupAct::ApplyScheme(s.id.clone()));
                                        }
                                        if ui.button("编辑").small().icon(IconName::Edit).clicked() {
                                            acts.push(GroupAct::EditScheme(s.id.clone()));
                                        }
                                        if ui.button("复制").small().icon(IconName::Copy).clicked() {
                                            acts.push(GroupAct::CopyScheme(s.id.clone()));
                                        }
                                        if ui
                                            .button("删除")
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
                    self.toast(ToastTone::Success, format!("已复制方案 \"{name}\""), None);
                }
            }
            GroupAct::DeleteScheme(id) => {
                self.pending_delete_scheme = Some((g.id.clone(), id));
                self.pending_effects.push(Effect::OpenDialog("delete-scheme"));
            }
            GroupAct::ApplyScheme(id) => {
                if let Some(s) = g.schemes.iter().find(|s| s.id == id) {
                    self.apply_scheme(g, s);
                }
            }
        }
    }

    fn apply_scheme(&mut self, g: &Group, s: &Scheme) {
        let mut ops: Vec<EnvOp> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for (k, v) in &s.values {
            if v.is_empty() {
                continue;
            }
            ops.push(EnvOp::set(k.clone(), v.clone()));
            names.push(k.clone());
        }
        let gid = g.id.clone();
        let sid = s.id.clone();
        let scope = g.scope;
        let msg = format!("变量组 \"{}\" 已切换至方案 \"{}\"", g.name, s.name);
        let mut change = Change::new(msg);
        if !ops.is_empty() {
            change = change.ops(scope, ops);
        }
        change = change.update(move |data| {
            if let Some(target) = data.groups.iter_mut().find(|x| x.id == gid) {
                target.active_scheme_id = Some(sid.clone());
            }
            for n in &names {
                logic::remove_disabled(data, scope, n);
            }
        });
        self.submit(change);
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
            .map(|v| (v.clone(), s.values.get(v).cloned().unwrap_or_default()))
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
        let title = if dr.id.is_some() { "编辑变量组" } else { "添加变量组" };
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
                ui.field("组名").required().children(|ui| {
                    ui.text_input(&mut dr.name).placeholder("例如 Java 环境");
                });
                ui.field("作用域").children(|ui| {
                    ui.radio_group(&mut dr.scope).horizontal().children(|g| {
                        g.item(Scope::User, "用户");
                        g.item(Scope::System, "系统");
                    });
                });
                ui.field("变量名")
                    .description("选择该组包含的环境变量")
                    .children(|ui| {
                        let submitted = ui
                            .text_input(&mut dr.var_input)
                            .placeholder("输入变量名，例如 JAVA_HOME")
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
                            if ui.button("添加").icon(IconName::Plus).small().clicked() {
                                add_clicked = true;
                            }
                            if ui.button("添加全部").small().clicked() {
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
            ui.close_dialog("group-sheet");
            return;
        }
        if save {
            let name = dr.name.trim().to_string();
            if name.is_empty() {
                dr.error = Some("请输入组名".into());
            } else if dr.variables.is_empty() {
                dr.error = Some("请至少添加一个变量".into());
            } else {
                dr.error = None;
                if let Some(id) = &dr.id {
                    if let Some(g) = self.data.groups.iter_mut().find(|g| &g.id == id) {
                        g.name = name.clone();
                        g.scope = dr.scope;
                        g.variables = dr.variables.clone();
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
                self.toast(ToastTone::Success, format!("变量组 \"{name}\" 已保存"), None);
                ui.close_dialog("group-sheet");
            }
        }
    }

    fn group_add_var(&mut self, dr: &mut GroupDraft, name: Option<&str>) {
        let n = name.unwrap_or(dr.var_input.trim()).trim().to_string();
        if n.is_empty() {
            return;
        }
        if dr.variables.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
            self.toast(ToastTone::Warning, "变量已存在", Some(n));
            return;
        }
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
        let title = if dr.id.is_some() { "编辑方案" } else { "添加方案" };
        ui.dialog("scheme-sheet")
            .title(format!("{title} - {}", group.name))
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
            ui.alert("当前为非管理员身份，应用系统变量方案时将弹出 UAC 授权窗口。")
                .warning()
                .icon(IconName::Shield);
        }
        ui.column().w_fill().gap(12).children(|ui| {
                ui.field("方案名称").required().children(|ui| {
                    ui.text_input(&mut dr.name).placeholder("例如 开发环境");
                });
                for (var, value) in dr.values.iter_mut() {
                    let sugg = self.value_suggestions(group.scope, var);
                    ui.field(var.clone())
                        .description("留空则不修改该变量")
                        .children(|ui| {
                            ui.text_input(value).mono().placeholder("不修改");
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
            ui.close_dialog("scheme-sheet");
            return;
        }
        if save {
            let name = dr.name.trim().to_string();
            if name.is_empty() {
                dr.error = Some("请输入方案名称".into());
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
            if let Some(g) = self.data.groups.iter_mut().find(|g| g.id == gid) {
                if let Some(s) = g.schemes.iter_mut().find(|s| s.id == saved_id) {
                    s.name = name.clone();
                    s.values = values.clone();
                } else {
                    g.schemes.push(Scheme {
                        id: saved_id.clone(),
                        name: name.clone(),
                        values: values.clone(),
                    });
                }
            }
            self.save_store();
            ui.close_dialog("scheme-sheet");
            if was_active {
                self.apply_scheme(
                    group,
                    &Scheme {
                        id: saved_id,
                        name: name.clone(),
                        values,
                    },
                );
            } else {
                self.toast(ToastTone::Success, format!("方案 \"{name}\" 已保存"), None);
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
            let note_s = if note.is_empty() {
                String::new()
            } else {
                format!(" - {note}")
            };
            out.push((format!("[当前{note_s}] {}", trunc(&cur)), cur));
        }
        for a in alts {
            if out.iter().any(|(_, v)| *v == a.value) {
                continue;
            }
            let note = if a.note.is_empty() {
                String::new()
            } else {
                format!("[{}] ", a.note)
            };
            out.push((format!("{note}{}", trunc(&a.value)), a.value.clone()));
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
                .alert_dialog("delete-group", "确认删除")
                .description(format!("确定要删除变量组 \"{name}\" 吗？"))
                .confirm("删除")
                .cancel("取消")
                .danger()
                .confirmed();
            if confirmed {
                self.pending_delete_group = None;
                self.data.groups.retain(|g| g.id != gid);
                self.save_store();
                self.toast(ToastTone::Success, format!("变量组 \"{name}\" 已删除"), None);
            } else if ui.dialog_dismissed("delete-group") {
                self.pending_delete_group = None;
            } else if !ui.is_dialog_open("delete-group") && !self.pending_open("delete-group") {
                self.pending_delete_group = None;
            }
        }

        if let Some((gid, sid)) = self.pending_delete_scheme.clone() {
            let confirmed = ui
                .alert_dialog("delete-scheme", "确认删除")
                .description("确定要删除这个方案吗？此操作不可撤销。")
                .confirm("删除")
                .cancel("取消")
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
                self.toast(ToastTone::Success, "方案已删除", None);
            } else if ui.dialog_dismissed("delete-scheme") {
                self.pending_delete_scheme = None;
            } else if !ui.is_dialog_open("delete-scheme") && !self.pending_open("delete-scheme") {
                self.pending_delete_scheme = None;
            }
        }
    }
}
