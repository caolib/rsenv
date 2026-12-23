//! 软件更新：自动/手动检查、下载、状态栏按钮与配置页卡片、退出时安装。

use std::path::PathBuf;
use std::time::Duration;

use cpui::Ui;

use crate::app::{RsenvApp, ToastTone};
use crate::core::model::UpdateFrequency;
use crate::core::updater::{self, UpdateInfo};
use crate::platform;

/// 启动后延迟自动检查的时间。
pub const STARTUP_DELAY: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq)]
pub enum UpdatePhase {
    Idle,
    Checking,
    Latest,
    Found(UpdateInfo),
    Downloading { info: UpdateInfo, percent: u8 },
    Ready { info: UpdateInfo, path: PathBuf },
    CheckFailed(String),
    DownloadFailed { info: UpdateInfo, error: String },
}

enum CardAct {
    Check,
    Download(UpdateInfo),
    OpenPage(String),
    Restart,
}

impl RsenvApp {
    // ------------------------------------------------------------ 调度

    fn update_check_due(&self, startup: bool) -> bool {
        let freq = self.data.settings.update_frequency;
        match freq {
            UpdateFrequency::Off => false,
            UpdateFrequency::EveryStart => startup,
            UpdateFrequency::Daily | UpdateFrequency::Weekly => {
                let now = chrono::Utc::now().timestamp();
                // 运行中按上次尝试时间计算，避免自动检查失败后反复请求。
                let last = if startup {
                    self.data.ui.last_update_check
                } else {
                    self.data.ui.last_update_check.max(self.update_auto_attempt)
                };
                last <= 0 || now.saturating_sub(last) >= freq.interval_secs()
            }
        }
    }

    fn can_auto_check(&self) -> bool {
        !self.tasks.checking_update
            && matches!(
                self.update,
                UpdatePhase::Idle | UpdatePhase::Latest | UpdatePhase::CheckFailed(_)
            )
    }

    /// 每帧调用：启动后延迟检查，以及运行中到达间隔时后台重查。
    pub(crate) fn poll_update(&mut self, ui: &mut Ui<'_>) {
        if !self.update_checked_this_run {
            let elapsed = self.app_started.elapsed();
            if elapsed < STARTUP_DELAY {
                ui.request_repaint_after(STARTUP_DELAY - elapsed);
                return;
            }
            self.update_checked_this_run = true;
            if self.update_check_due(true) && self.can_auto_check() {
                self.start_auto_check();
            }
        }
        let freq = self.data.settings.update_frequency;
        if matches!(freq, UpdateFrequency::Daily | UpdateFrequency::Weekly)
            && self.update_check_due(false)
            && self.can_auto_check()
        {
            self.start_auto_check();
        }
    }

    fn start_auto_check(&mut self) {
        self.update_auto_attempt = chrono::Utc::now().timestamp();
        self.start_update_check(false);
    }

    // ------------------------------------------------------------ 动作

    pub(crate) fn start_update_check(&mut self, manual: bool) {
        if self.tasks.checking_update {
            return;
        }
        if matches!(
            self.update,
            UpdatePhase::Downloading { .. } | UpdatePhase::Ready { .. }
        ) {
            return;
        }
        self.update = UpdatePhase::Checking;
        let mirror = self.data.settings.update_mirror.clone();
        self.tasks.check_update(manual, mirror);
    }

    pub(crate) fn start_update_download(&mut self, info: UpdateInfo) {
        if self.tasks.downloading_update {
            return;
        }
        if self.installed_exe.is_none() {
            let _ = platform::open_url(&info.page_url);
            return;
        }
        self.update = UpdatePhase::Downloading { info: info.clone(), percent: 0 };
        let mirror = self.data.settings.update_mirror.clone();
        self.tasks.download_update(info, mirror);
    }

    /// 重启并安装已下载的更新（不弹确认框）。
    pub(crate) fn restart_update(&mut self, ui: &mut Ui<'_>) {
        if !matches!(self.update, UpdatePhase::Ready { .. }) {
            return;
        }
        self.update_relaunch = true;
        self.save_store();
        ui.request_close();
    }

    pub(crate) fn on_update_checked(
        &mut self,
        manual: bool,
        result: Result<Option<UpdateInfo>, String>,
    ) {
        match result {
            Ok(Some(info)) => {
                self.update = UpdatePhase::Found(info);
                let now = chrono::Utc::now().timestamp();
                self.data.ui.last_update_check = now;
                self.update_checked_this_run = true;
                self.update_auto_attempt = now;
                self.save_store();
            }
            Ok(None) => {
                self.update = UpdatePhase::Latest;
                let now = chrono::Utc::now().timestamp();
                self.data.ui.last_update_check = now;
                self.update_checked_this_run = true;
                self.update_auto_attempt = now;
                self.save_store();
                if manual {
                    self.toast(ToastTone::Info, crate::t!("app-update-latest-toast"), None);
                }
            }
            Err(e) => {
                if manual {
                    self.toast(
                        ToastTone::Danger,
                        crate::t!("app-update-check-failed-toast"),
                        Some(e.clone()),
                    );
                }
                self.update = UpdatePhase::CheckFailed(e);
            }
        }
    }

    pub(crate) fn on_update_progress(&mut self, percent: u8) {
        if let UpdatePhase::Downloading { percent: p, .. } = &mut self.update {
            *p = percent;
        }
    }

    pub(crate) fn on_update_downloaded(
        &mut self,
        info: UpdateInfo,
        result: Result<PathBuf, String>,
    ) {
        match result {
            Ok(path) => {
                self.update = UpdatePhase::Ready { info, path };
            }
            Err(e) => {
                self.toast(
                    ToastTone::Danger,
                    crate::t!("config-update-download-failed", error = e.as_str()),
                    None,
                );
                self.update = UpdatePhase::DownloadFailed { info, error: e };
            }
        }
    }

    /// 窗口全部关闭、进程即将退出时调用：有已下载的安装包则启动退出后安装，
    /// 否则重置未完成的检查记录以便下次启动重查。
    pub(crate) fn finish_update_on_exit(&mut self) {
        if self.update_exit_spawned {
            return;
        }
        self.update_exit_spawned = true;
        match &self.update {
            UpdatePhase::Ready { info, path } if self.installed_exe.is_some() => {
                updater::after_exit(path, &info.sha256, self.update_relaunch);
            }
            UpdatePhase::Checking
            | UpdatePhase::Found(_)
            | UpdatePhase::Downloading { .. }
            | UpdatePhase::DownloadFailed { .. } => {
                if self.data.ui.last_update_check != 0 {
                    self.data.ui.last_update_check = 0;
                    self.save_store();
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ 状态栏

    pub(crate) fn update_status_button(&mut self, ui: &mut Ui<'_>) {
        enum Act {
            Download(UpdateInfo),
            OpenPage(String),
            Restart,
            Retry(UpdateInfo),
        }
        let mut act: Option<Act> = None;
        match &self.update {
            UpdatePhase::Found(info) => {
                let label =
                    crate::t!("app-update-available", version = info.version.as_str());
                let tip = if self.installed_exe.is_some() {
                    crate::t!("app-update-found-tip", version = info.version.as_str())
                } else {
                    crate::t!("app-update-portable-tip", version = info.version.as_str())
                };
                let r = ui.button(label).small().primary().tooltip(tip).response();
                if r.clicked() {
                    act = Some(if self.installed_exe.is_some() {
                        Act::Download(info.clone())
                    } else {
                        Act::OpenPage(info.page_url.clone())
                    });
                }
            }
            UpdatePhase::Downloading { info, percent } => {
                let label = crate::t!("app-update-downloading", percent = percent.to_string());
                let tip = crate::t!("app-update-downloading-tip", version = info.version.as_str());
                let r = ui
                    .button(label)
                    .small()
                    .loading(true)
                    .disabled(true)
                    .tooltip(tip)
                    .response();
                let _ = r;
            }
            UpdatePhase::Ready { info, .. } => {
                let tip = crate::t!("app-update-ready-tip", version = info.version.as_str());
                if ui
                    .button(crate::t!("app-update-restart"))
                    .small()
                    .primary()
                    .tooltip(tip)
                    .clicked()
                {
                    act = Some(Act::Restart);
                }
            }
            UpdatePhase::DownloadFailed { info, error } => {
                let tip = crate::t!("app-update-failed-tip", error = error.as_str());
                if ui
                    .button(crate::t!("app-update-retry"))
                    .small()
                    .tooltip(tip)
                    .clicked()
                {
                    act = Some(if self.installed_exe.is_some() {
                        Act::Retry(info.clone())
                    } else {
                        Act::OpenPage(info.page_url.clone())
                    });
                }
            }
            _ => {}
        }
        match act {
            Some(Act::Download(info)) | Some(Act::Retry(info)) => self.start_update_download(info),
            Some(Act::OpenPage(url)) => {
                let _ = platform::open_url(&url);
            }
            Some(Act::Restart) => self.restart_update(ui),
            None => {}
        }
    }

    // ------------------------------------------------------------ 配置页卡片

    fn update_status_text(&self) -> Option<String> {
        match &self.update {
            UpdatePhase::Idle | UpdatePhase::Checking => None,
            UpdatePhase::Latest => Some(crate::t!("config-update-latest").to_string()),
            UpdatePhase::Found(info) | UpdatePhase::Downloading { info, .. } => {
                if self.installed_exe.is_some() {
                    Some(crate::t!("config-update-found", version = info.version.as_str()))
                } else {
                    Some(crate::t!(
                        "config-update-found-portable",
                        version = info.version.as_str()
                    ))
                }
            }
            UpdatePhase::Ready { info, .. } => Some(if self.installed_exe.is_some() {
                crate::t!("config-update-ready", version = info.version.as_str())
            } else {
                crate::t!("config-update-ready-portable", version = info.version.as_str())
            }),
            UpdatePhase::CheckFailed(e) => {
                Some(crate::t!("config-update-check-failed", error = e.as_str()))
            }
            UpdatePhase::DownloadFailed { error, .. } => {
                Some(crate::t!("config-update-download-failed", error = error.as_str()))
            }
        }
    }

    pub(crate) fn update_card(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let mut act: Option<CardAct> = None;
        let status = self.update_status_text();
        let failed = matches!(
            self.update,
            UpdatePhase::CheckFailed(_) | UpdatePhase::DownloadFailed { .. }
        );
        let last_check = self.data.ui.last_update_check;
        ui.column()
            .w_fill()
            .gap(12)
            .p(16)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .children(|ui| {
                ui.text(crate::t!("config-update")).font_semibold();
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.text(crate::t!("config-update-check")).w(110);
                    let mut freq = self.data.settings.update_frequency;
                    let changed = ui.segmented(&mut freq).small().children(|g| {
                        for f in UpdateFrequency::ALL {
                            g.item(f, f.label());
                        }
                    });
                    if changed {
                        self.data.settings.update_frequency = freq;
                        self.save_store();
                    }
                });
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.text(crate::t!(
                        "config-update-current",
                        version = updater::current_version()
                    ))
                    .text_sm()
                    .muted();
                    if self.installed_exe.is_none() {
                        ui.text(crate::t!("config-update-portable")).text_sm().muted();
                    }
                });
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.text(crate::t!("config-update-mirror")).w(110);
                    let submitted = ui
                        .text_input(&mut self.update_mirror_input)
                        .placeholder(crate::t!("config-update-mirror-placeholder"))
                        .submitted();
                    if ui.button(crate::t!("config-apply")).small().clicked() || submitted {
                        let m = self
                            .update_mirror_input
                            .trim()
                            .trim_end_matches('/')
                            .to_string();
                        if m.is_empty()
                            || m.starts_with("http://")
                            || m.starts_with("https://")
                        {
                            self.update_mirror_input = m.clone();
                            self.data.settings.update_mirror = m;
                            self.save_store();
                            self.toast(
                                ToastTone::Info,
                                crate::t!("config-update-mirror-saved"),
                                None,
                            );
                        } else {
                            self.toast(
                                ToastTone::Warning,
                                crate::t!("config-update-mirror-invalid"),
                                None,
                            );
                        }
                    }
                });
                ui.text(crate::t!("config-update-mirror-hint")).text_sm().muted();
                if let Some(status) = &status {
                    if failed {
                        ui.text(status).text_sm().text_color(t.danger);
                    } else {
                        ui.text(status).text_sm();
                    }
                }
                if last_check > 0 {
                    ui.text(crate::t!(
                        "config-update-last-check",
                        time = crate::app::logic::relative_time(
                            last_check * 1000,
                            crate::core::model::now_ms()
                        )
                    ))
                    .text_sm()
                    .muted();
                }
                ui.row().gap(8).children(|ui| {
                    let (label, loading, primary) = match &self.update {
                        UpdatePhase::Idle | UpdatePhase::Latest => {
                            (crate::t!("config-update-check-btn").to_string(), false, true)
                        }
                        UpdatePhase::Checking => {
                            (crate::t!("config-update-checking").to_string(), true, true)
                        }
                        UpdatePhase::Found(_) => {
                            if self.installed_exe.is_some() {
                                (crate::t!("config-update-download-btn").to_string(), false, true)
                            } else {
                                (crate::t!("config-update-open-page").to_string(), false, true)
                            }
                        }
                        UpdatePhase::Downloading { percent, .. } => (
                            crate::t!("config-update-downloading", percent = percent.to_string()),
                            true,
                            true,
                        ),
                        UpdatePhase::Ready { .. } => {
                            (crate::t!("config-update-restart-btn").to_string(), false, true)
                        }
                        UpdatePhase::CheckFailed(_) => {
                            (crate::t!("config-update-retry-check").to_string(), false, true)
                        }
                        UpdatePhase::DownloadFailed { .. } => {
                            (crate::t!("config-update-retry-download").to_string(), false, true)
                        }
                    };
                    let disabled = loading;
                    let r = if primary {
                        ui.button(label).primary().small().loading(loading).disabled(disabled).response()
                    } else {
                        ui.button(label).small().loading(loading).disabled(disabled).response()
                    };
                    if r.clicked() {
                        match &self.update {
                            UpdatePhase::Idle | UpdatePhase::Latest | UpdatePhase::CheckFailed(_) => {
                                act = Some(CardAct::Check)
                            }
                            UpdatePhase::Found(info) => {
                                act = Some(if self.installed_exe.is_some() {
                                    CardAct::Download(info.clone())
                                } else {
                                    CardAct::OpenPage(info.page_url.clone())
                                });
                            }
                            UpdatePhase::Ready { .. } => act = Some(CardAct::Restart),
                            UpdatePhase::DownloadFailed { info, .. } => {
                                act = Some(if self.installed_exe.is_some() {
                                    CardAct::Download(info.clone())
                                } else {
                                    CardAct::OpenPage(info.page_url.clone())
                                });
                            }
                            _ => {}
                        }
                    }
                });
            });
        match act {
            Some(CardAct::Check) => self.start_update_check(true),
            Some(CardAct::Download(info)) => self.start_update_download(info),
            Some(CardAct::OpenPage(url)) => {
                let _ = platform::open_url(&url);
            }
            Some(CardAct::Restart) => self.restart_update(ui),
            None => {}
        }
    }
}

#[cfg(test)]
impl RsenvApp {
    /// 当前阶段是否在状态栏显示更新按钮。
    pub fn has_status_button(&self) -> bool {
        matches!(
            self.update,
            UpdatePhase::Found(_)
                | UpdatePhase::Downloading { .. }
                | UpdatePhase::Ready { .. }
                | UpdatePhase::DownloadFailed { .. }
        )
    }
}
