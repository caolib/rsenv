//! 变更描述与后台任务。所有注册表写入都经由 [`Change`] 在后台线程执行，
//! 成功后再更新本地数据并自动备份。

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use serde_json::Value;

use crate::core::backup::{self, BackupInfo, CleanupResult, ExportResult};
use crate::core::elevation::ApplyError;
use crate::core::env;
use crate::core::model::{EnvOp, Scope};
use crate::core::store::AppData;
use crate::core::updater::{self, UpdateInfo};

pub type DataUpdate = Box<dyn FnOnce(&mut AppData) + Send>;

/// 变更成功后在 UI 线程上执行的界面动作。
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    OpenDialog(&'static str),
    CloseDialog(&'static str),
    ClearPathEdit(Scope, String),
    ApplyTheme,
    RefreshBackups,
}

/// 写入注册表前先导出的备份（导入前备份）。失败时中止整个变更。
pub struct PreBackup {
    pub folder: PathBuf,
    pub name: String,
    pub config: Value,
    pub max: u32,
}

pub struct Change {
    pub system: Vec<EnvOp>,
    pub user: Vec<EnvOp>,
    /// 注册表写入成功后对本地数据的修改（禁用表、备用值、变量组等）
    pub on_success: Option<DataUpdate>,
    pub success_msg: String,
    /// 成功后是否自动备份
    pub backup: bool,
    pub effects: Vec<Effect>,
    pub pre_backup: Option<PreBackup>,
}

impl Change {
    pub fn new(msg: impl Into<String>) -> Change {
        Change {
            system: Vec::new(),
            user: Vec::new(),
            on_success: None,
            success_msg: msg.into(),
            backup: true,
            effects: Vec::new(),
            pre_backup: None,
        }
    }

    pub fn ops(mut self, scope: Scope, ops: Vec<EnvOp>) -> Change {
        match scope {
            Scope::System => self.system.extend(ops),
            Scope::User => self.user.extend(ops),
        }
        self
    }

    pub fn update(mut self, f: impl FnOnce(&mut AppData) + Send + 'static) -> Change {
        self.on_success = Some(Box::new(f));
        self
    }

    pub fn effect(mut self, e: Effect) -> Change {
        self.effects.push(e);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupKind {
    /// 手动导出：成功后在资源管理器中定位
    Manual,
    /// 变更后的自动备份：只在失败时提示
    Auto,
    /// 首次使用时的备份：成功前应用只读
    Initial,
}

pub enum TaskDone {
    Applied {
        result: Result<(), ApplyError>,
        on_success: Option<DataUpdate>,
        success_msg: String,
        backup: bool,
        effects: Vec<Effect>,
    },
    Backup {
        kind: BackupKind,
        result: Result<ExportResult, String>,
    },
    Backups {
        folder: PathBuf,
        result: Result<Vec<BackupInfo>, String>,
    },
    Cleanup {
        result: Result<CleanupResult, String>,
    },
    UpdateChecked {
        manual: bool,
        result: Result<Option<UpdateInfo>, String>,
    },
    UpdateProgress(u8),
    UpdateDownloaded {
        info: UpdateInfo,
        result: Result<PathBuf, String>,
    },
}

/// 后台任务执行器：线程 + channel，完成后用 [`cpui::Waker`] 唤醒 UI。
pub struct Tasks {
    tx: Sender<TaskDone>,
    rx: Receiver<TaskDone>,
    waker: Option<cpui::Waker>,
    /// 正在写入注册表（同一时间只允许一个变更）
    pub applying: bool,
    pub listing: bool,
    pub cleaning: bool,
    pub backups_running: usize,
    pub checking_update: bool,
    pub downloading_update: bool,
}

impl Default for Tasks {
    fn default() -> Self {
        let (tx, rx) = channel();
        Tasks {
            tx,
            rx,
            waker: None,
            applying: false,
            listing: false,
            cleaning: false,
            backups_running: 0,
            checking_update: false,
            downloading_update: false,
        }
    }
}

impl Tasks {
    pub fn set_waker(&mut self, waker: cpui::Waker) {
        if self.waker.is_none() {
            self.waker = Some(waker);
        }
    }

    fn spawn(&self, f: impl FnOnce() -> TaskDone + Send + 'static) {
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    /// 提交变更。已有变更在执行时返回 false。
    pub fn apply(&mut self, change: Change) -> bool {
        if self.applying {
            return false;
        }
        self.applying = true;
        let Change {
            system,
            user,
            on_success,
            success_msg,
            backup,
            effects,
            pre_backup,
        } = change;
        self.spawn(move || {
            let result = match pre_backup {
                Some(p) => backup::export_to_folder(&p.folder, &p.name, &p.config, p.max)
                    .map(|_| ())
                    .map_err(|e| ApplyError::Failed(crate::t!("core-prebackup-failed", error = format!("{e:#}")))),
                None => Ok(()),
            }
            .and_then(|()| env::apply_both(&system, &user));
            TaskDone::Applied {
                result,
                on_success,
                success_msg,
                backup,
                effects,
            }
        });
        true
    }

    pub fn backup(&mut self, kind: BackupKind, folder: PathBuf, name: String, config: Value, max: u32) {
        self.backups_running += 1;
        self.spawn(move || TaskDone::Backup {
            kind,
            result: backup::export_to_folder(&folder, &name, &config, max).map_err(|e| format!("{e:#}")),
        });
    }

    pub fn list_backups(&mut self, folder: PathBuf) {
        if self.listing {
            return;
        }
        self.listing = true;
        self.spawn(move || TaskDone::Backups {
            result: backup::list_backups(&folder).map_err(|e| format!("{e:#}")),
            folder,
        });
    }

    pub fn cleanup(&mut self, folder: PathBuf, current_key: String) {
        if self.cleaning {
            return;
        }
        self.cleaning = true;
        self.spawn(move || TaskDone::Cleanup {
            result: backup::cleanup_duplicates(&folder, &current_key).map_err(|e| format!("{e:#}")),
        });
    }

    /// 后台检查 GitHub 最新稳定版。
    pub fn check_update(&mut self, manual: bool, mirror: String) {
        if self.checking_update {
            return;
        }
        self.checking_update = true;
        let current = updater::current_version().to_string();
        self.spawn(move || TaskDone::UpdateChecked {
            manual,
            result: updater::check_latest(&current, &mirror),
        });
    }

    /// 后台下载并校验安装包；进度通过 `UpdateProgress` 报告。
    pub fn download_update(&mut self, info: UpdateInfo, mirror: String) {
        if self.downloading_update {
            return;
        }
        self.downloading_update = true;
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let progress = |p: u8| {
                let _ = tx.send(TaskDone::UpdateProgress(p));
                if let Some(w) = &waker {
                    w.wake();
                }
            };
            let result = updater::download(&info, &mirror, &progress);
            let _ = tx.send(TaskDone::UpdateDownloaded { info, result });
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn poll(&mut self) -> Vec<TaskDone> {
        let mut out = Vec::new();
        while let Ok(d) = self.rx.try_recv() {
            match &d {
                TaskDone::Applied { .. } => self.applying = false,
                TaskDone::Backup { .. } => self.backups_running = self.backups_running.saturating_sub(1),
                TaskDone::Backups { .. } => self.listing = false,
                TaskDone::Cleanup { .. } => self.cleaning = false,
                TaskDone::UpdateChecked { .. } => self.checking_update = false,
                TaskDone::UpdateProgress(_) => {}
                TaskDone::UpdateDownloaded { .. } => self.downloading_update = false,
            }
            out.push(d);
        }
        out
    }
}
