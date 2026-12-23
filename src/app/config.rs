//! 配置页：界面、敏感字段、导出位置、备份列表、导入与差异。

use std::collections::HashSet;
use std::path::PathBuf;

use cpui::{Color, FileDialog, IconName, TableColumn, Ui};
use serde_json::Value;

use crate::app::diff_view;
use crate::app::ops::{BackupKind, Change, Effect, PreBackup};
use crate::app::{Cmd, RsenvApp, ToastTone, fmt_size};
use crate::core::backup::{self, BackupInfo, ImportMode};
use crate::core::diff::{self, DiffRow};
use crate::core::model::{
    DEFAULT_FONT_SIZE, DEFAULT_PRIMARY_COLOR, Language, MAX_FONT_SIZE, MIN_FONT_SIZE, Scope,
    ThemeMode, normalize_color, parse_color_u32,
};
use crate::core::store::SettingsTab;
use crate::platform;

pub struct PendingImport {
    pub path: PathBuf,
    pub value: Value,
    pub mode: ImportMode,
}

pub struct BackupDiffState {
    pub path_diffs: Vec<backup::PathVarDiff>,
    pub json_rows: Vec<DiffRow>,
    /// 已展开的未变化行块（折叠块起始下标）
    pub expanded: HashSet<usize>,
}

#[derive(Clone, Copy, Debug)]
enum BackupAct {
    Diff,
    Import,
    Delete,
}

fn color_to_hex(c: Color) -> String {
    let ch = |v: f32| ((v.clamp(0.0, 1.0) * 255.0).round() as u32).min(255);
    format!("#{:02x}{:02x}{:02x}", ch(c.r), ch(c.g), ch(c.b))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BackupKindLabel {
    Initial,
    BeforeImport,
    Auto,
    Manual,
    Other,
}

impl BackupKindLabel {
    fn from_name(name: &str) -> Self {
        if backup::is_protected(name) {
            Self::Initial
        } else if name.starts_with(backup::PREFIX_BEFORE_IMPORT) {
            Self::BeforeImport
        } else if name.starts_with(backup::PREFIX_CHANGE) {
            Self::Auto
        } else if name.starts_with(backup::PREFIX_MANUAL) {
            Self::Manual
        } else {
            Self::Other
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Initial => crate::t!("config-kind-initial"),
            Self::BeforeImport => crate::t!("config-kind-before-import"),
            Self::Auto => crate::t!("config-kind-auto"),
            Self::Manual => crate::t!("config-kind-manual"),
            Self::Other => crate::t!("config-kind-other"),
        }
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
    pub(crate) fn settings_ui(&mut self, ui: &mut Ui<'_>) {
        self.sync_backups();
        let t = ui.theme();
        let dialog_open = ui.is_dialog_open("import")
            || self.pending_cleanup
            || self.pending_delete_backups.is_some()
            || self.backup_diff.is_some();
        let close = ui.key_pressed(cpui::Key::Escape) && !dialog_open && !self.pending_open("import");
        ui.column()
            .fill()
            .bg(t.background)
            .children(|ui| {
                ui.row().fill().children(|ui| {
                    let mut tab = self.data.ui.settings_tab;
                    ui.column()
                        .w(200)
                        .h_fill()
                        .p(8)
                        .gap(2)
                        .bg(t.surface)
                        .border(1, t.border)
                        .children(|ui| {
                            for (value, label, icon) in [
                                (SettingsTab::General, crate::t!("config-section-general"), IconName::Gear),
                                (SettingsTab::Appearance, crate::t!("config-section-appearance"), IconName::Eye),
                                (SettingsTab::Sensitive, crate::t!("config-section-sensitive"), IconName::Lock),
                                (SettingsTab::Backup, crate::t!("config-section-backup"), IconName::FolderOpen),
                                (SettingsTab::About, crate::t!("config-section-about"), IconName::Info),
                            ] {
                                ui.sidebar_item(&mut tab, value, label).icon(icon);
                            }
                        });
                    if tab != self.data.ui.settings_tab {
                        self.data.ui.settings_tab = tab;
                        self.save_store();
                    }
                    ui.scroll().fill().p(20).children(|ui| {
                        ui.column().w_fill().gap(12).children(|ui| match self.data.ui.settings_tab {
                            SettingsTab::General => self.general_card(ui),
                            SettingsTab::Appearance => self.appearance_card(ui),
                            SettingsTab::Sensitive => self.sensitive_card(ui),
                            SettingsTab::Backup => {
                                self.export_card(ui);
                                self.backup_card(ui);
                            }
                            SettingsTab::About => {
                                self.about_card(ui);
                                self.update_card(ui);
                            }
                        });
                    });
                });
            });
        if close {
            ui.close_window();
        }
    }

    fn sync_backups(&mut self) {
        let want = self.export_folder();
        let folder_mismatch = self.backups.as_ref().is_none_or(|(f, _)| *f != want);
        if (self.backups_stale || folder_mismatch) && !self.tasks.listing {
            self.tasks.list_backups(want);
            self.backups_stale = false;
        }
    }

    // ------------------------------------------------------------ 通用

    fn general_card(&mut self, ui: &mut Ui<'_>) {
        card(ui).children(|ui| {
            ui.text(crate::t!("config-general")).font_semibold();
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text(crate::t!("config-language")).w(110);
                let mut language = self.data.settings.language;
                let changed = ui.segmented(&mut language).small().children(|g| {
                    g.item(Language::ZhCn, Language::ZhCn.native_name());
                    g.item(Language::En, Language::En.native_name());
                });
                if changed {
                    self.data.settings.language = language;
                    self.save_store();
                }
            });
            let mut remember = self.data.settings.remember_window_geometry;
            if ui.switch(&mut remember, crate::t!("config-remember-window")).changed() {
                self.data.settings.remember_window_geometry = remember;
                if !remember {
                    self.window_save_at = None;
                }
                self.save_store();
            }
            ui.text(crate::t!("config-remember-window-hint")).text_sm().muted();
        });
    }

    // ------------------------------------------------------------ 外观

    fn appearance_card(&mut self, ui: &mut Ui<'_>) {
        card(ui).children(|ui| {
            ui.text(crate::t!("config-appearance")).font_semibold();
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text(crate::t!("config-theme")).w(110);
                let mut mode = self.data.settings.theme;
                let changed = ui.segmented(&mut mode).small().children(|g| {
                    g.item(ThemeMode::System, crate::t!("config-theme-system"));
                    g.item(ThemeMode::Light, crate::t!("config-theme-light"));
                    g.item(ThemeMode::Dark, crate::t!("config-theme-dark"));
                });
                if changed {
                    self.data.settings.theme = mode;
                    self.save_store();
                }
            });
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text(crate::t!("config-accent")).w(110);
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
                if ui.button(crate::t!("config-apply")).small().clicked() || submitted {
                    match normalize_color(&self.hex_input) {
                        Some(hex) => {
                            self.hex_input = hex.clone();
                            self.data.settings.primary_color = hex;
                            self.save_store();
                        }
                        None => self.toast(
                            ToastTone::Warning,
                            crate::t!("config-invalid-color"),
                            None,
                        ),
                    }
                }
                if ui.button(crate::t!("config-default")).small().clicked() {
                    self.data.settings.primary_color = DEFAULT_PRIMARY_COLOR.into();
                    self.hex_input = DEFAULT_PRIMARY_COLOR.into();
                    self.save_store();
                }
            });
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text(crate::t!("config-font")).w(110);
                let submitted = ui
                    .text_input(&mut self.font_input)
                    .placeholder(crate::t!("config-font-placeholder"))
                    .submitted();
                let applied = ui.button(crate::t!("config-apply")).small().clicked();
                if applied || submitted {
                    let f = self.font_input.trim().to_string();
                    self.data.settings.font_family = f;
                    self.save_store();
                    self.toast(ToastTone::Info, crate::t!("config-font-saved"), None);
                }
                if ui.button(crate::t!("config-default")).small().clicked() {
                    self.data.settings.font_family.clear();
                    self.font_input.clear();
                    self.save_store();
                    self.toast(ToastTone::Info, crate::t!("config-font-reset"), None);
                }
            });
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text(crate::t!("config-font-size")).w(110);
                let mut size = self.data.settings.font_size;
                if ui
                    .number_input(&mut size, MIN_FONT_SIZE..=MAX_FONT_SIZE)
                    .step(1)
                    .w(120)
                    .changed()
                {
                    self.data.settings.font_size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                    self.save_store();
                }
                if ui.button(crate::t!("config-default")).small().clicked() {
                    self.data.settings.font_size = DEFAULT_FONT_SIZE;
                    self.save_store();
                }
            });
            ui.text(crate::t!("config-font-hint"))
                .text_sm()
                .muted();
            ui.text(crate::t!("config-font-size-hint"))
                .text_sm()
                .muted();
        });
    }

    // ------------------------------------------------------------ 关于

    fn about_card(&mut self, ui: &mut Ui<'_>) {
        let logo = self.logo.clone();
        card(ui).children(|ui| {
            ui.text(crate::t!("config-about")).font_semibold();
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                if let Some(logo) = &logo {
                    ui.image(logo).size(48, 48);
                }
                ui.column().gap(2).children(|ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.text("rsenv").font_semibold();
                        ui.text(format!("v{}", env!("CARGO_PKG_VERSION"))).text_sm().muted();
                    });
                    ui.text(crate::t!("config-about-desc")).text_sm().muted();
                });
            });
            ui.row().w_fill().gap(8).children(|ui| {
                if ui.button(crate::t!("config-about-repo")).icon(IconName::ExternalLink).small().clicked() {
                    let _ = platform::open_url("https://github.com/caolib/rsenv");
                }
                if ui.button(crate::t!("config-about-issues")).icon(IconName::ExternalLink).small().clicked() {
                    let _ = platform::open_url("https://github.com/caolib/rsenv/issues");
                }
                if ui.button(crate::t!("config-about-releases")).icon(IconName::ExternalLink).small().clicked() {
                    let _ = platform::open_url(crate::core::updater::RELEASES_PAGE);
                }
            });
        });
    }

    // ------------------------------------------------------------ 敏感字段

    fn sensitive_card(&mut self, ui: &mut Ui<'_>) {
        card(ui).children(|ui| {
            ui.text(crate::t!("config-sensitive")).font_semibold();
            let mut en = self.data.settings.sensitive_fields_enabled;
            if ui.switch(&mut en, crate::t!("config-sensitive-enable")).changed() {
                self.data.settings.sensitive_fields_enabled = en;
                self.save_store();
            }
            ui.text(crate::t!("config-sensitive-hint"))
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
                .placeholder(crate::t!("config-keyword-placeholder"))
                .w(260)
                .submitted();
            let mut add = submitted;
            ui.row().gap(8).children(|ui| {
                if ui.button(crate::t!("config-keyword-add")).small().icon(IconName::Plus).clicked() {
                    add = true;
                }
            });
            if add {
                let k = self.new_keyword.trim().to_lowercase();
                if k.is_empty() {
                    self.toast(ToastTone::Warning, crate::t!("config-keyword-empty"), None);
                } else if self.data.settings.sensitive_keywords.contains(&k) {
                    self.toast(ToastTone::Warning, crate::t!("config-keyword-exists"), None);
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
            ui.text(crate::t!("config-export")).font_semibold();
            let mut display = self.data.settings.default_export_folder.clone();
            ui.text_input(&mut display)
                .read_only()
                .mono()
                .placeholder(crate::t!("config-export-placeholder"));
            ui.flow().w_fill().gap(8).items_center().children(|ui| {
                if ui.button(crate::t!("config-select")).icon(IconName::FolderOpen).small().clicked() {
                    ui.show_file_dialog(
                        "export-folder",
                        FileDialog::open_folder().title(crate::t!("config-export-choose")),
                    );
                }
                if ui.button(crate::t!("config-open")).icon(IconName::ExternalLink).small().clicked() {
                    let p = self.export_folder();
                    if let Err(e) = platform::open_path(&p) {
                        self.toast(ToastTone::Warning, crate::t!("config-open-folder-failed"), Some(format!("{e:#}")));
                    }
                }
                if ui.button(crate::t!("config-clear")).small().disabled(self.data.settings.default_export_folder.trim().is_empty()).clicked() {
                    self.data.settings.default_export_folder.clear();
                    self.save_store();
                    self.backups_stale = true;
                    self.backup_page = 0;
                }
            });
            if self.data.settings.default_export_folder.trim().is_empty() {
                let mut use_default = false;
                ui.alert(crate::t!("config-export-none-hint"))
                    .title(crate::t!("config-export-none"))
                    .warning()
                    .icon(IconName::Warning);
                if ui.button(crate::t!("config-export-use-default")).small().clicked() {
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
                        crate::t!("config-export-default-set"),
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
            ui.text(crate::t!("config-backups")).font_semibold();
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text(crate::t!("config-backups-max")).w(140);
                let mut max = self.data.settings.backup_max_files;
                if ui.number_input(&mut max, 1..=1000).step(1).w(120).changed() {
                    self.data.settings.backup_max_files = max.max(1);
                    self.save_store();
                }
            });
            ui.text(crate::t!("config-backups-max-hint"))
                .text_sm()
                .muted();
            let mut export = false;
            let mut import = false;
            ui.row().gap(8).children(|ui| {
                if ui.button(crate::t!("config-export-backup")).icon(IconName::Download).clicked() {
                    export = true;
                }
                if ui.button(crate::t!("config-import-backup")).icon(IconName::Upload).clicked() {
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
                        .title(crate::t!("config-import-choose"))
                        .filter(crate::t!("config-json-filter"), &["json"]),
                );
            }
            ui.separator();
            let (folder_opt, list) = match &self.backups {
                Some((f, l)) => (Some(f.clone()), l.clone()),
                None => (None, Vec::new()),
            };
            let count = list.len();
            let all_selected = count > 0 && list.iter().all(|b| self.backup_selected.contains(&b.path));
            let selected_count = list
                .iter()
                .filter(|b| self.backup_selected.contains(&b.path))
                .count();
            let mut refresh = false;
            let mut cleanup = false;
            let mut open_folder = false;
            ui.flow().w_fill().gap(6).items_center().children(|ui| {
                ui.text(crate::t!("config-backup-list", count = count)).font_medium();
                if count > 0 {
                    let mut all = all_selected;
                    if ui
                        .checkbox(&mut all, crate::t!("config-select-all"))
                        .indeterminate(selected_count > 0 && !all_selected)
                        .changed()
                    {
                        if all {
                            self.backup_selected
                                .extend(list.iter().map(|b| b.path.clone()));
                        } else {
                            self.backup_selected.clear();
                        }
                    }
                    if ui
                        .button(crate::t!("config-delete-selected", count = selected_count))
                        .icon(IconName::Trash)
                        .small()
                        .disabled(selected_count == 0)
                        .clicked()
                    {
                        let paths: Vec<PathBuf> = list
                            .iter()
                            .filter(|b| self.backup_selected.contains(&b.path))
                            .map(|b| b.path.clone())
                            .collect();
                        if !paths.is_empty() {
                            self.pending_delete_backups = Some(paths);
                            self.pending_effects.push(Effect::OpenDialog("delete-backups"));
                        }
                    }
                }
                let mut full = self.backup_time_full;
                if ui.segmented(&mut full).small().children(|g| {
                    g.item(false, crate::t!("config-time-relative"));
                    g.item(true, crate::t!("config-time-full"));
                }) {
                    self.backup_time_full = full;
                }
                if folder_opt.is_some()
                    && ui.button(crate::t!("config-open-folder")).icon(IconName::FolderOpen).small().clicked()
                {
                    open_folder = true;
                }
                if ui.button(crate::t!("config-refresh")).icon(IconName::Refresh).small().loading(listing).clicked() {
                    refresh = true;
                }
                if ui
                    .button(crate::t!("config-cleanup"))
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
                    self.toast(ToastTone::Warning, crate::t!("config-open-folder-failed"), Some(format!("{e:#}")));
                }
            }
            if cleanup {
                self.pending_cleanup = true;
                self.pending_effects.push(Effect::OpenDialog("cleanup-backups"));
            }
            if let Some(err) = self.backups_error.clone() {
                ui.alert(&err).warning().title(crate::t!("config-backups")).icon(IconName::Warning);
            }
            // 每页条数
            let mut ps = *self.data.ui.page_sizes.get("backups").unwrap_or(&10);
            let page_size = ps.max(1) as usize;
            if self.backups.is_none() {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.spinner().size(16);
                    ui.text(crate::t!("config-loading")).muted().text_sm();
                });
                return;
            }
            if list.is_empty() {
                ui.text(if self.backups_error.is_some() {
                    crate::t!("config-empty-error")
                } else {
                    crate::t!("config-empty")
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
                TableColumn::new("").w(36),
                TableColumn::new(crate::t!("config-col-time")).w(cpui::Sizing::Grow(1.6)),
                TableColumn::new(crate::t!("config-col-type")).w(cpui::Sizing::Grow(0.8)),
                TableColumn::new(crate::t!("config-col-vars")).w(cpui::Sizing::Grow(2.4)),
                TableColumn::new(crate::t!("config-col-size")).w(cpui::Sizing::Grow(0.8)),
                TableColumn::new(crate::t!("config-col-actions")).w(cpui::Sizing::Grow(1.4)),
            ];
            let mut acts: Vec<(usize, BackupAct)> = Vec::new();
            let now = crate::core::model::now_ms();
            let full_time = self.backup_time_full;
            let selected = &mut self.backup_selected;
            ui.table(&cols, slice.len())
                .row_height(36)
                .h((slice.len() as f32 + 1.0) * 36.0 + 24.0)
                .show(|row, i| {
                    let b: &BackupInfo = &slice[i];
                    row.cell(|ui| {
                        let mut checked = selected.contains(&b.path);
                        if ui.checkbox(&mut checked, "").changed() {
                            if checked {
                                selected.insert(b.path.clone());
                            } else {
                                selected.remove(&b.path);
                            }
                        }
                    });
                    let time = if full_time {
                        crate::app::logic::full_time(b.time_ms())
                    } else {
                        crate::app::logic::relative_time(b.time_ms(), now)
                    };
                    row.text(time);
                    let kind = BackupKindLabel::from_name(&b.name);
                    {
                        let kind_el = row.text(kind.text());
                        if b.protected {
                            kind_el.text_color(t.success);
                        } else if kind == BackupKindLabel::Auto {
                            kind_el.text_color(t.accent);
                        }
                    }
                    row.text(crate::t!(
                        "config-backup-summary",
                        system = b.system_count,
                        user = b.user_count,
                        system_path = b.system_path_items,
                        user_path = b.user_path_items
                    ))
                    .text_sm();
                    row.text(fmt_size(b.size));
                    row.cell(|ui| {
                        ui.row().gap(4).children(|ui| {
                            if ui
                                .button("")
                                .icon(IconName::FileDiff)
                                .icon_only()
                                .small()
                                .disabled(b.compare_key == cur_key)
                                .tooltip(crate::t!("config-diff"))
                                .clicked()
                            {
                                acts.push((start + i, BackupAct::Diff));
                            }
                            if ui
                                .button("")
                                .icon(IconName::Upload)
                                .icon_only()
                                .primary()
                                .small()
                                .tooltip(crate::t!("config-import"))
                                .clicked()
                            {
                                acts.push((start + i, BackupAct::Import));
                            }
                            if ui
                                .button("")
                                .icon(IconName::Trash)
                                .icon_only()
                                .small()
                                .tooltip(crate::t!("config-delete"))
                                .clicked()
                            {
                                acts.push((start + i, BackupAct::Delete));
                            }
                        });
                    });
                });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                if pages > 1 {
                    ui.pagination(&mut self.backup_page, pages).siblings(1);
                }
                ui.spacer();
                let ps_opts = [
                    (10u32, crate::t!("config-per-page", count = 10)),
                    (20u32, crate::t!("config-per-page", count = 20)),
                    (50u32, crate::t!("config-per-page", count = 50)),
                    (100u32, crate::t!("config-per-page", count = 100)),
                ];
                if ui.select(&mut ps, &ps_opts).small().w(110).changed() {
                    self.data.ui.page_sizes.insert("backups".into(), ps);
                    self.backup_page = 0;
                    self.save_store();
                }
            });
            for (idx, a) in acts {
                if let Some(b) = list.get(idx) {
                    match a {
                        BackupAct::Diff => self.open_backup_diff(b),
                        BackupAct::Import => {
                            let p = b.path.clone();
                            self.begin_import(p);
                        }
                        BackupAct::Delete => {
                            self.pending_delete_backups = Some(vec![b.path.clone()]);
                            self.pending_effects.push(Effect::OpenDialog("delete-backups"));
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
                .rows;
                self.backup_diff = Some(BackupDiffState {
                    path_diffs,
                    json_rows,
                    expanded: HashSet::new(),
                });
            }
            Err(e) => self.toast(ToastTone::Danger, crate::t!("config-read-failed"), Some(format!("{e:#}"))),
        }
    }

    // ------------------------------------------------------------ 对话框

    pub(crate) fn config_dialogs(&mut self, ui: &mut Ui<'_>) {
        self.import_sheet(ui);
        self.backup_diff_sheet(ui);

        if self.pending_cleanup {
            let confirmed = ui
                .alert_dialog("cleanup-backups", crate::t!("config-cleanup-title"))
                .description(crate::t!("config-cleanup-desc"))
                .confirm(crate::t!("config-cleanup-confirm"))
                .cancel(crate::t!("config-cancel"))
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

        if let Some(paths) = self.pending_delete_backups.clone() {
            let count = paths.len();
            let desc = if count == 1 {
                let name = paths[0]
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                crate::t!("config-delete-desc-one", name = name)
            } else {
                crate::t!("config-delete-desc-many", count = count)
            };
            let confirmed = ui
                .alert_dialog("delete-backups", crate::t!("config-delete-title"))
                .description(desc)
                .confirm(crate::t!("config-delete-confirm"))
                .cancel(crate::t!("config-cancel"))
                .danger()
                .confirmed();
            if confirmed {
                self.pending_delete_backups = None;
                match backup::delete_backups(&paths) {
                    Ok(n) => {
                        for p in &paths {
                            self.backup_selected.remove(p);
                        }
                        self.backups_stale = true;
                        self.toast(
                            ToastTone::Success,
                            crate::t!("config-deleted", count = n),
                            None,
                        );
                    }
                    Err(e) => {
                        self.backups_stale = true;
                        self.toast(
                            ToastTone::Danger,
                            crate::t!("config-delete-failed"),
                            Some(format!("{e:#}")),
                        );
                    }
                }
            } else if ui.dialog_dismissed("delete-backups") {
                self.pending_delete_backups = None;
            } else if !ui.is_dialog_open("delete-backups") && !self.pending_open("delete-backups") {
                self.pending_delete_backups = None;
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
        ui.dialog("import")
            .title(crate::t!("config-import-title"))
            .children(|ui| {
                ui.text(dr.path.display().to_string()).text_sm().muted().truncate().w_fill();
                ui.field(crate::t!("config-import-mode")).children(|ui| {
                    ui.radio_group(&mut dr.mode).horizontal().children(|g| {
                        g.item(ImportMode::Overwrite, crate::t!("config-import-overwrite"));
                        g.item(ImportMode::Incremental, crate::t!("config-import-incremental"));
                    });
                });
                ui.text(match dr.mode {
                    ImportMode::Overwrite => crate::t!("config-import-overwrite-desc"),
                    ImportMode::Incremental => crate::t!("config-import-incremental-desc"),
                })
                .text_sm()
                .muted();
                ui.alert(crate::t!("config-import-backup-hint")).primary().icon(IconName::Info);
                ui.text(crate::t!("config-import-summary")).font_semibold();
                ui.column().w_fill().gap(2).children(|ui| {
                    for line in &plan.summary {
                        ui.text(format!("· {line}")).text_sm();
                    }
                });
                let mut op_lines: Vec<String> = Vec::new();
                for op in &plan.system_ops {
                    op_lines.push(match op {
                        crate::core::model::EnvOp::Set { name, value, .. } => {
                            crate::t!("config-op-system-set", name = name, value = value)
                        }
                        crate::core::model::EnvOp::Delete { name } => {
                            crate::t!("config-op-system-delete", name = name)
                        }
                    });
                }
                for op in &plan.user_ops {
                    op_lines.push(match op {
                        crate::core::model::EnvOp::Set { name, value, .. } => {
                            crate::t!("config-op-user-set", name = name, value = value)
                        }
                        crate::core::model::EnvOp::Delete { name } => {
                            crate::t!("config-op-user-delete", name = name)
                        }
                    });
                }
                ui.text(crate::t!("config-registry-ops", count = op_lines.len())).font_semibold();
                if op_lines.is_empty() {
                    ui.text(crate::t!("config-registry-none")).text_sm().muted();
                } else {
                    ui.scroll()
                        .w_fill()
                        .h(200.0)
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
                    if ui.button(crate::t!("config-cancel")).clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(crate::t!("config-import-confirm"))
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
            let mut settings = plan.settings.clone();
            settings.language = self.data.settings.language;
            settings.font_size = self.data.settings.font_size;
            settings.remember_window_geometry = self.data.settings.remember_window_geometry;
            let alternatives = plan.alternatives.clone();
            let disabled = plan.disabled.clone();
            let groups = plan.groups.clone();
            let msg = if dr.mode == ImportMode::Overwrite {
                crate::t!("config-import-success-overwrite")
            } else {
                crate::t!("config-import-success-incremental")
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
        let Some(mut st) = self.backup_diff.take() else {
            return;
        };
        let t = ui.theme();
        let mut close = ui.key_pressed(cpui::Key::Escape);
        let (_, win_h) = ui.window_size();
        let has_path = !st.path_diffs.is_empty();
        let pad = 16.0;
        let gap = 10.0;
        let close_h = 32.0;
        let label_h = 18.0;
        let inner_h = win_h - pad * 2.0;
        let path_h = if has_path {
            (win_h * 0.22).clamp(80.0, 200.0)
        } else {
            0.0
        };
        let gaps = if has_path { gap * 3.0 } else { gap * 2.0 };
        let json_h = (inner_h - close_h - label_h - path_h - gaps).max(120.0);
        ui.overlay(cpui::Place::Fill)
            .bg(t.surface)
            .p(pad)
            .gap(gap)
            .children(|ui| {
                if has_path {
                    diff_view::path_diff_view(ui, &st.path_diffs, path_h);
                }
                ui.row().w_fill().gap(0).children(|ui| {
                    ui.text(crate::t!("config-diff-left"))
                        .text_sm()
                        .muted()
                        .w(cpui::Sizing::Grow(1.0));
                    ui.text(crate::t!("config-diff-right"))
                        .text_sm()
                        .muted()
                        .w(cpui::Sizing::Grow(1.0));
                });
                diff_view::diff_view(ui, &st.json_rows, json_h, &mut st.expanded);
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui.button(crate::t!("config-close")).primary().clicked() {
                        close = true;
                    }
                });
            });
        if !close {
            self.backup_diff = Some(st);
        }
    }
}
