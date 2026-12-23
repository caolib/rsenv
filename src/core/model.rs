//! 数据模型。字段命名与旧插件备份 JSON（version 1.2.0）保持兼容。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    System,
    User,
}

impl Scope {
    pub const ALL: [Scope; 2] = [Scope::System, Scope::User];

    pub fn key(self) -> &'static str {
        match self {
            Scope::System => "system",
            Scope::User => "user",
        }
    }

    pub fn label(self) -> &'static str {
        crate::i18n::scope_label(self)
    }

    pub fn parse(s: &str) -> Scope {
        if s.eq_ignore_ascii_case("system") {
            Scope::System
        } else {
            Scope::User
        }
    }
}

/// 备份文件中的变量条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VarEntry {
    pub name: String,
    pub value: String,
    /// REG_EXPAND_SZ 标记；旧备份缺省为 None，由写入规则推断。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expand: Option<bool>,
}

/// 注册表写操作。提权 helper 通过 JSON 接收。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum EnvOp {
    Set {
        name: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expand: Option<bool>,
    },
    Delete {
        name: String,
    },
}

impl EnvOp {
    pub fn set(name: impl Into<String>, value: impl Into<String>) -> EnvOp {
        EnvOp::Set {
            name: name.into(),
            value: value.into(),
            expand: None,
        }
    }

    pub fn set_with_expand(
        name: impl Into<String>,
        value: impl Into<String>,
        expand: Option<bool>,
    ) -> EnvOp {
        EnvOp::Set {
            name: name.into(),
            value: value.into(),
            expand,
        }
    }

    pub fn delete(name: impl Into<String>) -> EnvOp {
        EnvOp::Delete { name: name.into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn key(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> ThemeMode {
        match s {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => ThemeMode::System,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LayoutMode {
    #[default]
    Card,
    Table,
}

impl LayoutMode {
    pub fn key(self) -> &'static str {
        match self {
            LayoutMode::Card => "card",
            LayoutMode::Table => "table",
        }
    }
}

/// 自动检查更新的频率。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UpdateFrequency {
    EveryStart,
    #[default]
    Daily,
    Weekly,
    Off,
}

impl UpdateFrequency {
    pub const ALL: [UpdateFrequency; 4] = [
        UpdateFrequency::EveryStart,
        UpdateFrequency::Daily,
        UpdateFrequency::Weekly,
        UpdateFrequency::Off,
    ];

    pub fn key(self) -> &'static str {
        match self {
            UpdateFrequency::EveryStart => "everyStart",
            UpdateFrequency::Daily => "daily",
            UpdateFrequency::Weekly => "weekly",
            UpdateFrequency::Off => "off",
        }
    }

    pub fn parse(s: &str) -> UpdateFrequency {
        match s {
            "everyStart" => UpdateFrequency::EveryStart,
            "weekly" => UpdateFrequency::Weekly,
            "off" => UpdateFrequency::Off,
            _ => UpdateFrequency::Daily,
        }
    }

    pub fn label(self) -> &'static str {
        crate::i18n::update_frequency_label(self)
    }

    /// 两次自动检查之间的最短间隔（秒）；每次启动与关闭时不按时间间隔。
    pub fn interval_secs(self) -> i64 {
        match self {
            UpdateFrequency::EveryStart | UpdateFrequency::Off => 0,
            UpdateFrequency::Daily => 24 * 60 * 60,
            UpdateFrequency::Weekly => 7 * 24 * 60 * 60,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Language {
    #[default]
    ZhCn,
    En,
}

impl Language {
    pub const COUNT: usize = 2;
    pub const ALL: [Language; Self::COUNT] = [Language::ZhCn, Language::En];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn key(self) -> &'static str {
        self.tag()
    }

    pub const fn tag(self) -> &'static str {
        match self {
            Language::ZhCn => "zh-CN",
            Language::En => "en-US",
        }
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Language::ZhCn => "简体中文",
            Language::En => "English",
        }
    }

    pub fn parse(s: &str) -> Language {
        if s.eq_ignore_ascii_case("en") || s.eq_ignore_ascii_case("en-US") {
            Language::En
        } else {
            Language::ZhCn
        }
    }
}

pub const DEFAULT_PRIMARY_COLOR: &str = "#2563eb";
pub const DEFAULT_BACKUP_MAX_FILES: u32 = 100;
pub const DEFAULT_FONT_SIZE: u32 = 14;
pub const MIN_FONT_SIZE: u32 = 11;
pub const MAX_FONT_SIZE: u32 = 20;

pub fn default_sensitive_keywords() -> Vec<String> {
    [
        "key",
        "token",
        "password",
        "secret",
        "credential",
        "auth",
        "apikey",
        "api_key",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: ThemeMode,
    pub primary_color: String,
    pub font_family: String,
    pub font_size: u32,
    pub sensitive_fields_enabled: bool,
    pub sensitive_keywords: Vec<String>,
    pub layout_mode: LayoutMode,
    pub language: Language,
    pub default_export_folder: String,
    pub backup_max_files: u32,
    pub update_frequency: UpdateFrequency,
    /// 更新下载/检查使用的镜像前缀（用户手动填写，空则直连 GitHub）
    pub update_mirror: String,
    /// 是否保存并恢复窗口位置/大小/最大化状态
    pub remember_window_geometry: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeMode::System,
            primary_color: DEFAULT_PRIMARY_COLOR.into(),
            font_family: String::new(),
            font_size: DEFAULT_FONT_SIZE,
            sensitive_fields_enabled: true,
            sensitive_keywords: default_sensitive_keywords(),
            layout_mode: LayoutMode::Card,
            language: Language::ZhCn,
            default_export_folder: String::new(),
            backup_max_files: DEFAULT_BACKUP_MAX_FILES,
            update_frequency: UpdateFrequency::Daily,
            update_mirror: String::new(),
            remember_window_geometry: true,
        }
    }
}

pub fn normalize_color(s: &str) -> Option<String> {
    let c = s.trim().to_ascii_lowercase();
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
    ok.then_some(c)
}

pub fn parse_color_u32(s: &str) -> Option<u32> {
    normalize_color(s).and_then(|c| u32::from_str_radix(&c[1..], 16).ok())
}

fn value_to_u32(v: &Value) -> Option<u32> {
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()).map(|f| f.floor().max(1.0) as u32),
        Value::String(s) => s.trim().parse::<f64>().ok().map(|f| f.floor().max(1.0) as u32),
        _ => None,
    }
}

impl Settings {
    /// 宽松解析：缺失或非法字段回退默认值。兼容旧字段 `startupExportMaxFiles`。
    pub fn from_value(v: &Value) -> Settings {
        let mut s = Settings::default();
        s.merge_from_value(v);
        s
    }

    /// 用 JSON 中存在的字段覆盖当前设置。
    pub fn merge_from_value(&mut self, v: &Value) {
        let Some(o) = v.as_object() else { return };
        if let Some(t) = o.get("theme").and_then(Value::as_str) {
            self.theme = ThemeMode::parse(t);
        }
        if let Some(c) = o.get("primaryColor").and_then(Value::as_str) {
            self.primary_color = normalize_color(c).unwrap_or_else(|| DEFAULT_PRIMARY_COLOR.into());
        }
        if let Some(f) = o.get("fontFamily").and_then(Value::as_str) {
            self.font_family = f.replace(['<', '>', '{', '}'], "").trim().chars().take(200).collect();
        }
        if let Some(n) = o.get("fontSize").and_then(value_to_u32) {
            self.font_size = n.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        }
        if let Some(b) = o.get("sensitiveFieldsEnabled").and_then(Value::as_bool) {
            self.sensitive_fields_enabled = b;
        }
        if let Some(arr) = o.get("sensitiveKeywords").and_then(Value::as_array) {
            self.sensitive_keywords = arr
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(l) = o.get("layoutMode").and_then(Value::as_str) {
            self.layout_mode = if l == "table" { LayoutMode::Table } else { LayoutMode::Card };
        }
        if let Some(l) = o.get("language").and_then(Value::as_str) {
            self.language = Language::parse(l);
        }
        if let Some(d) = o.get("defaultExportFolder").and_then(Value::as_str) {
            self.default_export_folder = d.trim().to_string();
        }
        let max = o
            .get("backupMaxFiles")
            .or_else(|| o.get("startupExportMaxFiles"))
            .and_then(value_to_u32);
        if let Some(m) = max {
            self.backup_max_files = m;
        }
        if let Some(u) = o.get("updateCheck").and_then(Value::as_str) {
            self.update_frequency = UpdateFrequency::parse(u);
        }
        if let Some(m) = o.get("updateMirror").and_then(Value::as_str) {
            self.update_mirror = m.trim().chars().take(300).collect();
        }
        if let Some(b) = o.get("rememberWindowGeometry").and_then(Value::as_bool) {
            self.remember_window_geometry = b;
        }
    }

    /// 完整设置（本地存储用）。
    pub fn to_value(&self) -> Value {
        let mut v = self.to_backup_value();
        if let Value::Object(o) = &mut v {
            o.insert("layoutMode".into(), Value::String(self.layout_mode.key().into()));
            o.insert("language".into(), Value::String(self.language.key().into()));
            o.insert("updateCheck".into(), Value::String(self.update_frequency.key().into()));
            o.insert("updateMirror".into(), Value::String(self.update_mirror.clone()));
            o.insert("fontSize".into(), Value::from(self.font_size));
            o.insert("rememberWindowGeometry".into(), Value::from(self.remember_window_geometry));
        }
        v
    }

    /// 备份文件中的设置字段（与旧插件一致，不含 layoutMode）。
    pub fn to_backup_value(&self) -> Value {
        serde_json::json!({
            "theme": self.theme.key(),
            "primaryColor": self.primary_color,
            "fontFamily": self.font_family,
            "sensitiveFieldsEnabled": self.sensitive_fields_enabled,
            "sensitiveKeywords": self.sensitive_keywords,
            "defaultExportFolder": self.default_export_folder,
            "backupMaxFiles": self.backup_max_files,
        })
    }

    pub fn is_sensitive(&self, name: &str) -> bool {
        if !self.sensitive_fields_enabled {
            return false;
        }
        let lower = name.to_lowercase();
        self.sensitive_keywords
            .iter()
            .any(|k| !k.is_empty() && lower.contains(k.as_str()))
    }
}

/// 按作用域分开存放的映射：`{ "system": {...}, "user": {...} }`。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scoped<T> {
    #[serde(default)]
    pub system: BTreeMap<String, T>,
    #[serde(default)]
    pub user: BTreeMap<String, T>,
}

impl<T> Default for Scoped<T> {
    fn default() -> Self {
        Scoped {
            system: BTreeMap::new(),
            user: BTreeMap::new(),
        }
    }
}

impl<T> Scoped<T> {
    pub fn get(&self, scope: Scope) -> &BTreeMap<String, T> {
        match scope {
            Scope::System => &self.system,
            Scope::User => &self.user,
        }
    }

    pub fn get_mut(&mut self, scope: Scope) -> &mut BTreeMap<String, T> {
        match scope {
            Scope::System => &mut self.system,
            Scope::User => &mut self.user,
        }
    }
}

impl<T: Serialize> Scoped<T> {
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// 备用值。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AltValue {
    pub value: String,
    #[serde(default)]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<i64>,
}

pub const MAX_ALTERNATIVES: usize = 20;

pub type Alternatives = Scoped<Vec<AltValue>>;

pub fn alternatives_from_value(v: &Value) -> Alternatives {
    let mut out = Alternatives::default();
    for scope in Scope::ALL {
        let Some(map) = v.get(scope.key()).and_then(Value::as_object) else { continue };
        for (name, list) in map {
            let Some(arr) = list.as_array() else { continue };
            let items: Vec<AltValue> = arr
                .iter()
                .filter_map(|item| match item {
                    Value::String(s) => Some(AltValue {
                        value: s.clone(),
                        note: String::new(),
                        added_at: None,
                    }),
                    Value::Object(o) => {
                        let value = match o.get("value") {
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Null) | None => return None,
                            Some(other) => other.to_string(),
                        };
                        Some(AltValue {
                            value,
                            note: o.get("note").and_then(Value::as_str).unwrap_or("").to_string(),
                            added_at: o.get("addedAt").and_then(Value::as_i64),
                        })
                    }
                    Value::Null => None,
                    other => Some(AltValue {
                        value: other.to_string(),
                        note: String::new(),
                        added_at: None,
                    }),
                })
                .collect();
            out.get_mut(scope).insert(name.clone(), items);
        }
    }
    out
}

/// 被禁用变量：值暂存在本地，注册表中删除。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisabledVar {
    pub value: String,
    #[serde(default)]
    pub disabled_at: i64,
}

pub type DisabledVars = Scoped<DisabledVar>;

pub fn disabled_from_value(v: &Value) -> DisabledVars {
    let mut out = DisabledVars::default();
    for scope in Scope::ALL {
        let Some(map) = v.get(scope.key()).and_then(Value::as_object) else { continue };
        for (name, item) in map {
            let value = match item.get("value") {
                Some(Value::String(s)) => s.clone(),
                _ => continue,
            };
            let disabled_at = item.get("disabledAt").and_then(Value::as_i64).unwrap_or(0);
            out.get_mut(scope)
                .insert(name.clone(), DisabledVar { value, disabled_at });
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scheme {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub values: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub name: String,
    pub scope: Scope,
    #[serde(default)]
    pub variables: Vec<String>,
    #[serde(default)]
    pub schemes: Vec<Scheme>,
    #[serde(default)]
    pub active_scheme_id: Option<String>,
}

fn id_string(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn str_map(v: Option<&Value>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(o) = v.and_then(Value::as_object) {
        for (k, val) in o {
            let s = match val {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            out.insert(k.clone(), s);
        }
    }
    out
}

pub fn groups_from_value(v: &Value) -> Vec<Group> {
    let Some(arr) = v.as_array() else { return Vec::new() };
    arr.iter()
        .filter_map(|g| {
            let o: &Map<String, Value> = g.as_object()?;
            let id = id_string(o.get("id")).unwrap_or_else(new_id);
            let name = o.get("name").and_then(Value::as_str)?.to_string();
            let scope = Scope::parse(o.get("scope").and_then(Value::as_str).unwrap_or("user"));
            let variables = o
                .get("variables")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default();
            let schemes = o
                .get("schemes")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|s| {
                            Some(Scheme {
                                id: id_string(s.get("id")).unwrap_or_else(new_id),
                                name: s.get("name").and_then(Value::as_str)?.to_string(),
                                values: str_map(s.get("values")),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let active_scheme_id = id_string(o.get("activeSchemeId"));
            Some(Group {
                id,
                name,
                scope,
                variables,
                schemes,
                active_scheme_id,
            })
        })
        .collect()
}

pub fn groups_to_value(groups: &[Group]) -> Value {
    serde_json::to_value(groups).unwrap_or(Value::Array(Vec::new()))
}

/// 生成唯一 id（毫秒时间戳 + 进程内计数，避免同一毫秒重复）。
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let ms = chrono::Utc::now().timestamp_millis();
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    if n == 0 {
        ms.to_string()
    } else {
        format!("{ms}{n:03}")
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_lenient_parse() {
        let s = Settings::from_value(&json!({
            "theme": "dark",
            "primaryColor": "#ZZZZZZ",
            "startupExportMaxFiles": 5.7,
            "sensitiveKeywords": ["Token", "", "key"],
            "fontSize": 16,
            "rememberWindowGeometry": false,
        }));
        assert_eq!(s.theme, ThemeMode::Dark);
        assert_eq!(s.primary_color, DEFAULT_PRIMARY_COLOR);
        assert_eq!(s.backup_max_files, 5);
        assert_eq!(s.sensitive_keywords, vec!["token", "key"]);
        assert_eq!(s.font_size, 16);
        assert!(!s.remember_window_geometry);
        let clamped = Settings::from_value(&json!({ "fontSize": 99 }));
        assert_eq!(clamped.font_size, MAX_FONT_SIZE);
        assert!(Settings::default().remember_window_geometry);
        assert!(s.is_sensitive("GITHUB_TOKEN"));
        assert!(!s.is_sensitive("JAVA_HOME"));
    }

    #[test]
    fn alternatives_accept_strings_and_objects() {
        let a = alternatives_from_value(&json!({
            "user": { "A": ["x", {"value": "y", "note": "n"}, {"note": "no value"}] }
        }));
        let list = &a.user["A"];
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].value, "x");
        assert_eq!(list[1].note, "n");
    }

    #[test]
    fn groups_round_trip() {
        let v = json!([{
            "id": 1710000000000u64, "name": "G", "scope": "system",
            "variables": ["A"],
            "schemes": [{"id": "s1", "name": "S", "values": {"A": "1"}}],
            "activeSchemeId": "s1"
        }]);
        let g = groups_from_value(&v);
        assert_eq!(g[0].id, "1710000000000");
        assert_eq!(g[0].scope, Scope::System);
        let back = groups_to_value(&g);
        assert_eq!(back[0]["activeSchemeId"], "s1");
        assert_eq!(groups_from_value(&back), g);
    }

    #[test]
    fn env_op_json() {
        let ops = vec![EnvOp::set("A", "1"), EnvOp::delete("B")];
        let s = serde_json::to_string(&ops).unwrap();
        assert_eq!(s, r#"[{"op":"set","name":"A","value":"1"},{"op":"delete","name":"B"}]"#);
    }
}
