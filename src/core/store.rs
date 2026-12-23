//! 本地持久化：`%APPDATA%\rsenv\data.json`（原子写入）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::model::{
    Alternatives, DisabledVars, Group, Settings, alternatives_from_value, disabled_from_value,
    groups_from_value, groups_to_value,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowState {
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub maximized: bool,
}

fn finite_f32(v: Option<&Value>) -> Option<f32> {
    v.and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map(|n| n as f32)
}

/// 设置页侧边栏分类。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Sensitive,
    Backup,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 5] = [
        SettingsTab::General,
        SettingsTab::Appearance,
        SettingsTab::Sensitive,
        SettingsTab::Backup,
        SettingsTab::About,
    ];

    pub fn key(self) -> &'static str {
        match self {
            SettingsTab::General => "general",
            SettingsTab::Appearance => "appearance",
            SettingsTab::Sensitive => "sensitive",
            SettingsTab::Backup => "backup",
            SettingsTab::About => "about",
        }
    }

    pub fn parse(s: &str) -> SettingsTab {
        match s {
            "appearance" => SettingsTab::Appearance,
            "sensitive" => SettingsTab::Sensitive,
            "backup" => SettingsTab::Backup,
            "about" => SettingsTab::About,
            _ => SettingsTab::General,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiState {
    /// 主页展开的面板 key
    pub panels: Vec<String>,
    pub first_use_done: bool,
    pub page_sizes: BTreeMap<String, u32>,
    /// Path 变量卡片展开状态（key: `system:path` / `user:path`）
    pub path_cards: BTreeMap<String, bool>,
    pub window: WindowState,
    /// 上次成功检查更新的 Unix 时间（秒），0 表示从未检查。
    pub last_update_check: i64,
    /// 设置页上次选中的分类
    pub settings_tab: SettingsTab,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppData {
    pub settings: Settings,
    pub groups: Vec<Group>,
    pub alternatives: Alternatives,
    pub disabled: DisabledVars,
    pub ui: UiState,
}

impl AppData {
    pub fn from_value(v: &Value) -> AppData {
        let ui = v.get("ui");
        AppData {
            settings: v.get("settings").map(Settings::from_value).unwrap_or_default(),
            groups: v.get("groups").map(groups_from_value).unwrap_or_default(),
            alternatives: v.get("alternatives").map(alternatives_from_value).unwrap_or_default(),
            disabled: v.get("disabled").map(disabled_from_value).unwrap_or_default(),
            ui: UiState {
                panels: ui
                    .and_then(|u| u.get("panels"))
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_else(default_panels),
                first_use_done: ui
                    .and_then(|u| u.get("firstUseDone"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                page_sizes: ui
                    .and_then(|u| u.get("pageSizes"))
                    .and_then(Value::as_object)
                    .map(|o| {
                        o.iter()
                            .filter_map(|(k, v)| Some((k.clone(), v.as_u64()? as u32)))
                            .collect()
                    })
                    .unwrap_or_default(),
                path_cards: ui
                    .and_then(|u| u.get("pathCards"))
                    .and_then(Value::as_object)
                    .map(|o| {
                        o.iter()
                            .filter_map(|(k, v)| Some((k.clone(), v.as_bool()?)))
                            .collect()
                    })
                    .unwrap_or_default(),
                window: ui
                    .and_then(|u| u.get("window"))
                    .map(|w| WindowState {
                        x: finite_f32(w.get("x")),
                        y: finite_f32(w.get("y")),
                        width: finite_f32(w.get("width")).filter(|n| *n > 0.0),
                        height: finite_f32(w.get("height")).filter(|n| *n > 0.0),
                        maximized: w.get("maximized").and_then(Value::as_bool).unwrap_or(false),
                    })
                    .unwrap_or_default(),
                last_update_check: ui
                    .and_then(|u| u.get("lastUpdateCheck"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                settings_tab: ui
                    .and_then(|u| u.get("settingsTab"))
                    .and_then(Value::as_str)
                    .map(SettingsTab::parse)
                    .unwrap_or_default(),
            },
        }
    }

    pub fn to_value(&self) -> Value {
        json!({
            "version": 1,
            "settings": self.settings.to_value(),
            "groups": groups_to_value(&self.groups),
            "alternatives": self.alternatives.to_value(),
            "disabled": self.disabled.to_value(),
            "ui": {
                "panels": self.ui.panels,
                "firstUseDone": self.ui.first_use_done,
                "pageSizes": self.ui.page_sizes,
                "pathCards": self.ui.path_cards,
                "window": {
                    "x": self.ui.window.x,
                    "y": self.ui.window.y,
                    "width": self.ui.window.width,
                    "height": self.ui.window.height,
                    "maximized": self.ui.window.maximized,
                },
                "lastUpdateCheck": self.ui.last_update_check,
                "settingsTab": self.ui.settings_tab.key(),
            }
        })
    }
}

pub fn default_panels() -> Vec<String> {
    vec!["system-path".into(), "user-path".into(), "system".into(), "user".into()]
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn default_location() -> Result<Store> {
        let base = dirs::config_dir().context(crate::t!("core-config-dir-missing"))?;
        Ok(Store::at(base.join("rsenv").join("data.json")))
    }

    pub fn at(path: PathBuf) -> Store {
        Store { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 读取数据；文件不存在返回默认值；损坏时把原文件改名为 `.bad-<时间戳>` 后返回默认值。
    pub fn load(&self) -> AppData {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            let mut d = AppData::default();
            d.ui.panels = default_panels();
            return d;
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => AppData::from_value(&v),
            Err(_) => {
                let bad = self.path.with_extension(format!("bad-{}", super::model::now_ms()));
                let _ = std::fs::rename(&self.path, bad);
                let mut d = AppData::default();
                d.ui.panels = default_panels();
                d
            }
        }
    }

    pub fn save(&self, data: &AppData) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| crate::t!("core-create-dir-failed", path = dir.display().to_string()))?;
        }
        let text = serde_json::to_string_pretty(&data.to_value())?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, text)
            .with_context(|| crate::t!("core-write-failed", path = tmp.display().to_string()))?;
        std::fs::rename(&tmp, &self.path)
            .with_context(|| crate::t!("core-save-failed", path = self.path.display().to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{AltValue, DisabledVar, LayoutMode, Scheme, Scope, UpdateFrequency};

    fn tmp_store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("rsenv-store-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store::at(dir.join("data.json"))
    }

    #[test]
    fn round_trip() {
        let store = tmp_store("rt");
        let mut d = store.load();
        assert_eq!(d.ui.panels, default_panels());
        d.settings.layout_mode = LayoutMode::Table;
        d.alternatives.user.insert(
            "A".into(),
            vec![AltValue { value: "1".into(), note: "n".into(), added_at: Some(5) }],
        );
        d.disabled.system.insert("B".into(), DisabledVar { value: "2".into(), disabled_at: 7 });
        d.groups.push(Group {
            id: "g".into(),
            name: "G".into(),
            scope: Scope::User,
            variables: vec!["A".into()],
            schemes: vec![Scheme { id: "s".into(), name: "S".into(), values: [("A".into(), "x".into())].into() }],
            active_scheme_id: None,
        });
        d.ui.page_sizes.insert("t".into(), 50);
        d.ui.path_cards.insert("system:path".into(), false);
        d.ui.first_use_done = true;
        d.settings.update_frequency = UpdateFrequency::Weekly;
        d.settings.update_mirror = "https://mirror.example/".into();
        d.ui.last_update_check = 1234567890;
        d.ui.settings_tab = SettingsTab::Backup;
        d.settings.font_size = 16;
        d.settings.remember_window_geometry = false;
        d.ui.window = WindowState {
            x: Some(120.0),
            y: Some(80.0),
            width: Some(1280.0),
            height: Some(800.0),
            maximized: true,
        };
        store.save(&d).unwrap();
        assert_eq!(store.load(), d);
        let _ = std::fs::remove_dir_all(store.path().parent().unwrap());
    }

    #[test]
    fn corrupt_file_is_kept_aside() {
        let store = tmp_store("bad");
        std::fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        std::fs::write(store.path(), "{oops").unwrap();
        let d = store.load();
        assert_eq!(d.settings, Settings::default());
        assert!(!store.path().exists());
        let _ = std::fs::remove_dir_all(store.path().parent().unwrap());
    }
}
