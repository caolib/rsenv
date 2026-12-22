//! 配置页：界面、敏感字段、导出位置、备份列表、导入与差异。

use std::path::PathBuf;

use cpui::{Color, FileDialog, IconName, Side, TableColumn, Ui};
use serde_json::Value;

use crate::app::diff_view;
use crate::app::ops::{BackupKind, Change, Effect, PreBackup};
use crate::app::{Cmd, RsenvApp, ToastTone, fmt_size};
use crate::core::backup::{self, BackupInfo, ImportMode};
use crate::core::diff::{self, DiffRow};
use crate::core::model::{
    DEFAULT_PRIMARY_COLOR, Scope, ThemeMode, normalize_color, parse_color_u32,
};
use crate::platform;

pub struct PendingImport {
    pub path: PathBuf,
    pub value: Value,
    pub mode: ImportMode,
}

pub struct BackupDiffState {
    pub title: String,
    pub path_diffs: Vec<backup::PathVarDiff>,
    pub json_rows: Vec<DiffRow>,
}

#[derive(Clone, Copy, Debug)]
enum BackupAct {
    Diff,
    Import,
}

fn color_to_hex(c: Color) -> String {
    let ch = |v: f32| ((v.clamp(0.0, 1.0) * 255.0).round() as u32).min(255);
    format!("#{:02x}{:02x}{:02x}", ch(c.r), ch(c.g), ch(c.b))
}

fn backup_kind_name(name: &str) -> &'static str {
    if backup::is_protected(name) {
        "首次"
    } else if name.starts_with(backup::PREFIX_BEFORE_IMPORT) {
        "导入前"
    } else if name.starts_with(backup::PREFIX_CHANGE) {
        "自动"
    } else if name.starts_with(backup::PREFIX_MANUAL) {
        "手动"
    } else {
        "其他"
    }
}

fn card<'u, 'a>(ui: &'u mut Ui<'a>) -> cpui::Container<'u, 'a> {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .gap(12)
        .p(16)
        .bg(t.surface)
        .border(1, t.border)
        .rounded(t.radius_lg)
}

impl RsenvApp {
    pub(crate) fn config_page(&mut self, ui: &mut Ui<'_>) {
        self.sync_backups();
        ui.scroll().fill().p(20).children(|ui| {
            ui.column().w_fill().gap(12).children(|ui| {
                self.interface_card(ui);
                self.sensitive_card(ui);
                self.export_card(ui);
                self.backup_card(ui);
            });
        });
    }

    fn sync_backups(&mut self) {
        let want = self.export_folder();
        let folder_mismatch = self.backups.as_ref().is_none_or(|(f, _)| *f != want);
        if (self.backups_stale || folder_mismatch) && !self.tasks.listing {
            self.tasks.list_backups(want);
            self.backups_stale = false;
        }
    }

    // ------------------------------------------------------------ 界面

    fn interface_card(&mut self, ui: &mut Ui<'_>) {
        card(ui).children(|ui| {
            ui.text("界面").font_semibold();
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text("主题").w(110);
                let mut mode = self.data.settings.theme;
                let changed = ui.segmented(&mut mode).small().children(|g| {
                    g.item(ThemeMode::System, "跟随系统");
                    g.item(ThemeMode::Light, "浅色");
                    g.item(ThemeMode::Dark, "深色");
                });
                if changed {
                    self.data.settings.theme = mode;
                    self.save_store();
                }
            });
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text("主题色").w(110);
                let rgb = parse_color_u32(&self.data.settings.primary_color).unwrap_or(0x2563eb);
                let mut c = Color::hex(rgb);
                let presets = [
                    Color::hex(0x2563eb),
                    Color::hex(0x16a34a),
                    Color::hex(0x7c3aed),
                    Color::hex(0xdc2626),
                    Color::hex(0xea580c),
                ];
                if ui.color_picker(&mut c).presets(&presets).changed() {
                    let hex = color_to_hex(c);
                    self.data.settings.primary_color = hex.clone();
                    self.hex_input = hex;
                    self.save_store();
                }
                let submitted = ui
                    .text_input(&mut self.hex_input)
                    .placeholder("#2563eb")
                    .mono()
                    .w(120)
                    .submitted();
                if ui.button("应用").small().clicked() || submitted {
                    match normalize_color(&self.hex_input) {
                        Some(hex) => {
                            self.hex_input = hex.clone();
                            self.data.settings.primary_color = hex;
                            self.save_store();
                        }
                        None => self.toast(
                            ToastTone::Warning,
                            "颜色格式无效，请输入如 #2563eb",
                            None,
                        ),
                    }
                }
                if ui.button("默认").small().clicked() {
                    self.data.settings.primary_color = DEFAULT_PRIMARY_COLOR.into();
                    self.hex_input = DEFAULT_PRIMARY_COLOR.into();
                    self.save_store();
                }
            });
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text("字体").w(110);
                let submitted = ui
                    .text_input(&mut self.font_input)
                    .placeholder("例如 Microsoft YaHei UI")
                    .submitted();
                let applied = ui.button("应用").small().clicked();
                if applied || submitted {
                    let f = self.font_input.trim().to_string();
                    self.data.settings.font_family = f;
                    self.save_store();
                    self.toast(ToastTone::Info, "字体设置已保存，重启应用后生效", None);
                }
                if ui.button("默认").small().clicked() {
                    self.data.settings.font_family.clear();
                    self.font_input.clear();
                    self.save_store();
                    self.toast(ToastTone::Info, "已恢复默认字体，重启应用后生效", None);
                }
            });
            ui.text("字体可填写多个字体名（逗号分隔），重启后生效。")
                .text_sm()
                .muted();
        });
    }

    // ------------------------------------------------------------ 敏感字段

    fn sensitive_card(&mut self, ui: &mut Ui<'_>) {
        card(ui).children(|ui| {
            ui.text("敏感字段").font_semibold();
            let mut en = self.data.settings.sensitive_fields_enabled;
            if ui.switch(&mut en, "启用敏感字段遮挡").changed() {
                self.data.settings.sensitive_fields_enabled = en;
                self.save_store();
            }
            ui.text("变量名包含以下关键词（不区分大小写）时，默认遮挡变量值（长度大于 10 个字符才会遮挡）。")
                .text_sm()
                .muted();
            let mut remove: Option<usize> = None;
            let kws = self.data.settings.sensitive_keywords.clone();
            ui.flow().w_fill().gap(6).children(|ui| {
                for (i, k) in kws.iter().enumerate() {
                    ui.key(i, |ui| {
                        if ui.badge(k).closable().closed() {
                            remove = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = remove {
                self.data.settings.sensitive_keywords.remove(i);
                self.save_store();
            }
            let submitted = ui
                .text_input(&mut self.new_keyword)
                .placeholder("添加关键词，例如 private_key")
                .w(260)
                .submitted();
            let mut add = submitted;
            ui.row().gap(8).children(|ui| {
                if ui.button("添加关键词").small().icon(IconName::Plus).clicked() {
                    add = true;
                }
            });
            if add {
                let k = self.new_keyword.trim().to_lowercase();
                if k.is_empty() {
                    self.toast(ToastTone::Warning, "请输入关键词", None);
                } else if self.data.settings.sensitive_keywords.contains(&k) {
                    self.toast(ToastTone::Warning, "关键词已存在", None);
                } else {
                    self.data.settings.sensitive_keywords.push(k);
                    self.new_keyword.clear();
                    self.save_store();
                }
            }
        });
    }

    // ------------------------------------------------------------ 导出位置

    fn export_card(&mut self, ui: &mut Ui<'_>) {
        card(ui).children(|ui| {
            ui.text("导出位置").font_semibold();
            let mut display = self.data.settings.default_export_folder.clone();
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text_input(&mut display)
                    .read_only()
                    .mono()
                    .placeholder("未设置（默认使用 文档\\rsenv-backups）");
                if ui.button("选择").icon(IconName::FolderOpen).small().clicked() {
                    ui.show_file_dialog(
                        "export-folder",
                        FileDialog::open_folder().title("选择默认导出文件夹"),
                    );
                }
                if ui.button("打开").icon(IconName::ExternalLink).small().clicked() {
                    let p = self.export_folder();
                    if let Err(e) = platform::open_path(&p) {
                        self.toast(ToastTone::Warning, "无法打开文件夹", Some(format!("{e:#}")));
                    }
                }
                if ui.button("清空").small().disabled(self.data.settings.default_export_folder.trim().is_empty()).clicked() {
                    self.data.settings.default_export_folder.clear();
                    self.save_store();
                    self.backups_stale = true;
                    self.backup_page = 0;
                }
            });
            if self.data.settings.default_export_folder.trim().is_empty() {
                let mut use_default = false;
                ui.alert("未设置默认导出文件夹，环境变量变更后将不会自动备份。")
                    .title("未设置导出位置")
                    .warning()
                    .icon(IconName::Warning);
                if ui.button("使用默认位置").small().clicked() {
                    use_default = true;
                }
                if use_default {
                    let def = backup::default_folder();
                    self.data.settings.default_export_folder = def.to_string_lossy().into_owned();
                    self.save_store();
                    self.backups_stale = true;
                    self.backup_page = 0;
                    self.toast(
                        ToastTone::Success,
                        "已设置默认导出位置",
                        Some(def.display().to_string()),
                    );
                }
            }
        });
    }

    // ------------------------------------------------------------ 备份文件

    fn backup_card(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let cur_key = diff::compare_key(&self.current_config());
        let listing = self.tasks.listing;
        let cleaning = self.tasks.cleaning;
        card(ui).children(|ui| {
            ui.text("备份文件").font_semibold();
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text("最多保留备份数").w(140);
                let mut max = self.data.settings.backup_max_files;
                if ui.number_input(&mut max, 1..=1000).step(1).w(120).changed() {
                    self.data.settings.backup_max_files = max.max(1);
                    self.save_store();
                }
                ui.text("超出时自动将较旧的备份移入回收站（首次备份不计入、不删除）")
                    .text_sm()
                    .muted();
            });
            let mut export = false;
            let mut import = false;
            ui.row().gap(8).children(|ui| {
                if ui.button("导出备份").icon(IconName::Download).clicked() {
                    export = true;
                }
                if ui.button("导入备份").icon(IconName::Upload).clicked() {
                    import = true;
                }
            });
            if export {
                let folder = self.export_folder();
                let config = backup::with_export_time(self.current_config());
                let max = self.data.settings.backup_max_files;
                self.tasks.backup(
                    BackupKind::Manual,
                    folder,
                    backup::file_name(backup::PREFIX_MANUAL),
                    config,
                    max,
                );
            }
            if import {
                ui.show_file_dialog(
                    "import-file",
                    FileDialog::open_file()
                        .title("选择备份文件")
                        .filter("JSON 备份", &["json"]),
                );
            }
            ui.separator();
            let (folder_opt, list) = match &self.backups {
                Some((f, l)) => (Some(f.clone()), l.clone()),
                None => (None, Vec::new()),
            };
            let count = list.len();
            let mut refresh = false;
            let mut cleanup = false;
            let mut open_folder = false;
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(format!("备份列表（{count} 个）")).font_medium();
                ui.spacer();
                let mut full = self.backup_time_full;
                if ui.segmented(&mut full).small().children(|g| {
                    g.item(false, "相对时间");
                    g.item(true, "完整时间");
                }) {
                    self.backup_time_full = full;
                }
                if folder_opt.is_some()
                    && ui.button("打开文件夹").icon(IconName::FolderOpen).small().clicked()
                {
                    open_folder = true;
                }
                if ui.button("刷新").icon(IconName::Refresh).small().loading(listing).clicked() {
                    refresh = true;
                }
                if ui
                    .button("清理重复")
                    .icon(IconName::Trash)
                    .small()
                    .loading(cleaning)
                    .disabled(list.is_empty() || cleaning)
                    .clicked()
                {
                    cleanup = true;
                }
            });
            if refresh {
                self.backups_stale = true;
            }
            if open_folder {
                let p = folder_opt.clone().unwrap_or_else(|| self.export_folder());
                if let Err(e) = platform::open_path(&p) {
                    self.toast(ToastTone::Warning, "无法打开文件夹", Some(format!("{e:#}")));
                }
            }
            if cleanup {
                self.pending_cleanup = true;
                self.pending_effects.push(Effect::OpenDialog("cleanup-backups"));
            }
            if let Some(err) = self.backups_error.clone() {
                ui.alert(&err).warning().title("备份列表").icon(IconName::Warning);
            }
            // 每页条数
            let mut ps = *self.data.ui.page_sizes.get("backups").unwrap_or(&10);
            let ps_opts = [
                (10u32, "10 条/页"),
                (20u32, "20 条/页"),
                (50u32, "50 条/页"),
                (100u32, "100 条/页"),
            ];
            if ui.select(&mut ps, &ps_opts).small().w(110).changed() {
                self.data.ui.page_sizes.insert("backups".into(), ps);
                self.backup_page = 0;
                self.save_store();
            }
            let page_size = ps.max(1) as usize;
            if self.backups.is_none() {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.spinner().size(16);
                    ui.text("正在读取备份…").muted().text_sm();
                });
                return;
            }
            if list.is_empty() {
                ui.text(if self.backups_error.is_some() {
                    "文件夹不存在或无法读取。"
                } else {
                    "该文件夹中还没有备份文件。"
                })
                .muted()
                .text_sm();
                return;
            }
            let pages = list.len().div_ceil(page_size);
            if self.backup_page >= pages {
                self.backup_page = pages - 1;
            }
            let start = self.backup_page * page_size;
            let end = (start + page_size).min(list.len());
            let slice = &list[start..end];
            let cols = [
                TableColumn::new("时间").w(cpui::Sizing::Grow(1.6)),
                TableColumn::new("类型").w(cpui::Sizing::Grow(0.8)),
                TableColumn::new("变量").w(cpui::Sizing::Grow(2.4)),
                TableColumn::new("大小").w(cpui::Sizing::Grow(0.8)),
                TableColumn::new("操作").w(cpui::Sizing::Grow(1.4)),
            ];
            let mut acts: Vec<(usize, BackupAct)> = Vec::new();
            let now = crate::core::model::now_ms();
            let full_time = self.backup_time_full;
            ui.table(&cols, slice.len())
                .row_height(36)
                .h((slice.len() as f32 + 1.0) * 36.0 + 24.0)
                .show(|row, i| {
                    let b: &BackupInfo = &slice[i];
                    let time = if full_time {
                        crate::app::logic::full_time(b.time_ms())
                    } else {
                        crate::app::logic::relative_time(b.time_ms(), now)
                    };
                    row.text(time);
                    let kind = backup_kind_name(&b.name);
                    {
                        let kind_el = row.text(kind);
                        if b.protected {
                            kind_el.text_color(t.success);
                        } else if kind == "自动" {
                            kind_el.text_color(t.accent);
                        }
                    }
                    row.text(format!(
                        "系统 {} / 用户 {}　Path {} / {}",
                        b.system_count, b.user_count, b.system_path_items, b.user_path_items
                    ))
                    .text_sm();
                    row.text(fmt_size(b.size));
                    row.cell(|ui| {
                        ui.row().gap(4).children(|ui| {
                            if ui
                                .button("差异")
                                .small()
                                .icon(IconName::FileDiff)
                                .disabled(b.compare_key == cur_key)
                                .clicked()
                            {
                                acts.push((start + i, BackupAct::Diff));
                            }
                            if ui
                                .button("导入")
                                .small()
                                .primary()
                                .icon(IconName::Upload)
                                .clicked()
                            {
                                acts.push((start + i, BackupAct::Import));
                            }
                        });
                    });
                });
            if pages > 1 {
                ui.pagination(&mut self.backup_page, pages).siblings(1);
            }
            for (idx, a) in acts {
                if let Some(b) = list.get(idx) {
                    match a {
                        BackupAct::Diff => self.open_backup_diff(b),
                        BackupAct::Import => {
                            let p = b.path.clone();
                            self.begin_import(p);
                        }
                    }
                }
            }
        });
    }

    fn open_backup_diff(&mut self, b: &BackupInfo) {
        match backup::read_backup(&b.path) {
            Ok(bv) => {
                let cur = self.current_config();
                let path_diffs = backup::path_var_diffs(&cur, &bv);
                let json_rows = diff::diff_json(
                    &backup::without_path_vars(&cur),
                    &backup::without_path_vars(&bv),
                )
                .folded(3);
                self.backup_diff = Some(BackupDiffState {
                    title: format!("与备份的差异 - {}", b.name),
                    path_diffs,
                    json_rows,
                });
                self.pending_effects.push(Effect::OpenDialog("backup-diff"));
            }
            Err(e) => self.toast(ToastTone::Danger, "读取备份文件失败", Some(format!("{e:#}"))),
        }
    }

    // ------------------------------------------------------------ 对话框

    pub(crate) fn config_dialogs(&mut self, ui: &mut Ui<'_>) {
        self.import_sheet(ui);
        self.backup_diff_sheet(ui);

        if self.pending_cleanup {
            let confirmed = ui
                .alert_dialog("cleanup-backups", "清理重复备份")
                .description("确定清理重复备份文件吗？会将配置内容完全相同的旧备份移入回收站。")
                .confirm("清理")
                .cancel("取消")
                .danger()
                .confirmed();
            if confirmed {
                self.pending_cleanup = false;
                let folder = self
                    .backups
                    .as_ref()
                    .map(|(f, _)| f.clone())
                    .unwrap_or_else(|| self.export_folder());
                let key = diff::compare_key(&self.current_config());
                self.tasks.cleanup(folder, key);
            } else if ui.dialog_dismissed("cleanup-backups") {
                self.pending_cleanup = false;
            } else if !ui.is_dialog_open("cleanup-backups") && !self.pending_open("cleanup-backups") {
                self.pending_cleanup = false;
            }
        }
    }

    fn import_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(mut dr) = self.pending_import.take() else {
            return;
        };
        let t = ui.theme();
        let plan = backup::plan_import(dr.mode, &dr.value, &self.data, &self.snap);
        let busy = self.tasks.applying;
        let mut confirm = false;
        let mut cancel = false;
        ui.sheet("import")
            .title("导入备份")
            .description(dr.path.display().to_string())
            .side(Side::Right)
            .size(620)
            .children(|ui| {
                ui.field("导入模式").children(|ui| {
                    ui.radio_group(&mut dr.mode).horizontal().children(|g| {
                        g.item(ImportMode::Overwrite, "覆盖");
                        g.item(ImportMode::Incremental, "增量");
                    });
                });
                ui.text(match dr.mode {
                    ImportMode::Overwrite => {
                        "覆盖：用备份替换本地设置、备用值、变量组与禁用状态，并写入备份中的全部变量（不删除当前多出的变量）。"
                    }
                    ImportMode::Incremental => {
                        "增量：只补充缺失项；Path 类变量按项合并，已有的变量组与备用值保持不变。"
                    }
                })
                .text_sm()
                .muted();
                ui.alert("导入前会自动备份当前配置。").primary().icon(IconName::Info);
                ui.text("变更摘要").font_semibold();
                ui.column().w_fill().gap(2).children(|ui| {
                    for line in &plan.summary {
                        ui.text(format!("· {line}")).text_sm();
                    }
                });
                let mut op_lines: Vec<String> = Vec::new();
                for op in &plan.system_ops {
                    op_lines.push(match op {
                        crate::core::model::EnvOp::Set { name, value } => {
                            format!("[系统] 设置 {name} = {value}")
                        }
                        crate::core::model::EnvOp::Delete { name } => format!("[系统] 删除 {name}"),
                    });
                }
                for op in &plan.user_ops {
                    op_lines.push(match op {
                        crate::core::model::EnvOp::Set { name, value } => {
                            format!("[用户] 设置 {name} = {value}")
                        }
                        crate::core::model::EnvOp::Delete { name } => format!("[用户] 删除 {name}"),
                    });
                }
                ui.text(format!("注册表操作（{} 项）", op_lines.len())).font_semibold();
                if op_lines.is_empty() {
                    ui.text("无需写入注册表").text_sm().muted();
                } else {
                    ui.scroll()
                        .w_fill()
                        .h_fill()
                        .bordered()
                        .rounded(t.radius)
                        .p(8)
                        .children(|ui| {
                            ui.column().w_fill().gap(2).children(|ui| {
                                for l in &op_lines {
                                    ui.text(l).mono().text_sm().selectable().w_fill().truncate();
                                }
                            });
                        });
                }
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                    if ui
                        .button("确认导入")
                        .primary()
                        .icon(IconName::Upload)
                        .loading(busy)
                        .disabled(busy)
                        .clicked()
                    {
                        confirm = true;
                    }
                });
                if ui.action(Cmd::Save) && !busy {
                    confirm = true;
                }
            });
        let open_after = self.pending_open("import") || ui.is_dialog_open("import");
        let dismissed = ui.dialog_dismissed("import");
        let mut close = false;
        let mut keep = true;
        if confirm {
            let max = self.data.settings.backup_max_files;
            let pre_folder = self.export_folder();
            let pre_config = backup::with_export_time(self.current_config());
            let settings = plan.settings.clone();
            let alternatives = plan.alternatives.clone();
            let disabled = plan.disabled.clone();
            let groups = plan.groups.clone();
            let msg = if dr.mode == ImportMode::Overwrite {
                "备份导入成功（覆盖）"
            } else {
                "备份导入成功（增量）"
            };
            let mut change = Change::new(msg)
                .ops(Scope::System, plan.system_ops.clone())
                .ops(Scope::User, plan.user_ops.clone())
                .update(move |data| {
                    data.settings = settings;
                    data.alternatives = alternatives;
                    data.disabled = disabled;
                    data.groups = groups;
                })
                .effect(Effect::ApplyTheme)
                .effect(Effect::CloseDialog("import"))
                .effect(Effect::RefreshBackups);
            change.backup = false;
            change.pre_backup = Some(PreBackup {
                folder: pre_folder,
                name: backup::file_name(backup::PREFIX_BEFORE_IMPORT),
                config: pre_config,
                max,
            });
            if self.submit(change) {
                close = true;
                keep = false;
            }
        } else if cancel || dismissed {
            close = true;
            keep = false;
        }
        if close {
            ui.close_dialog("import");
        }
        if keep && open_after {
            self.pending_import = Some(dr);
        }
    }

    fn backup_diff_sheet(&mut self, ui: &mut Ui<'_>) {
        let Some(st) = self.backup_diff.take() else {
            return;
        };
        let mut close = false;
        ui.sheet("backup-diff")
            .title(&st.title)
            .size(720)
            .children(|ui| {
                ui.text("Path 变量差异").font_semibold();
                diff_view::path_diff_view(ui, &st.path_diffs, 160.0);
                ui.text("其他配置差异").font_semibold();
                diff_view::diff_view(ui, &st.json_rows, 300.0);
                ui.text("红色为当前配置中移除/被替换的内容，绿色为备份中新增/替换后的内容。")
                    .text_sm()
                    .muted();
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button("关闭").primary().clicked() {
                        close = true;
                    }
                });
            });
        let open_after = self.pending_open("backup-diff") || ui.is_dialog_open("backup-diff");
        let dismissed = ui.dialog_dismissed("backup-diff");
        if close || dismissed {
            ui.close_dialog("backup-diff");
        } else if open_after {
            self.backup_diff = Some(st);
        }
    }
}
