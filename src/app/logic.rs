//! 与 UI 无关的视图数据与本地数据操作。

use std::cell::RefCell;
use std::collections::HashMap;

use crate::core::env::Snapshot;
use crate::core::model::{AltValue, DisabledVar, EnvOp, MAX_ALTERNATIVES, Scope, now_ms};
use crate::core::path_var::{
    PathKind, clean_path, dedupe_key, is_checkable_windows_path, is_path_list_var, is_url,
    path_kind, split_path_value,
};
use crate::core::store::AppData;

/// 主页展示用的变量（注册表中的 + 本地禁用的）。
#[derive(Clone, Debug, PartialEq)]
pub struct VarView {
    pub scope: Scope,
    pub name: String,
    pub value: String,
    pub disabled: bool,
    pub disabled_at: i64,
    pub is_path: bool,
}

/// 合并注册表变量与禁用变量；注册表实际存在的变量始终优先展示（避免外部重建后被本地禁用记录遮蔽）。
/// 排序：启用在前（按名称），禁用在后（按禁用时间）。
pub fn merged_vars(snap: &Snapshot, data: &AppData, scope: Scope) -> Vec<VarView> {
    let disabled = data.disabled.get(scope);
    let mut out: Vec<VarView> = snap
        .vars(scope)
        .iter()
        .map(|v| VarView {
            scope,
            name: v.name.clone(),
            value: v.value.clone(),
            disabled: false,
            disabled_at: 0,
            is_path: is_path_list_var(&v.name, &v.value),
        })
        .collect();
    out.extend(
        disabled
            .iter()
            .filter(|(name, _)| snap.find(scope, name).is_none())
            .map(|(name, d)| VarView {
                scope,
                name: name.clone(),
                value: d.value.clone(),
                disabled: true,
                disabled_at: d.disabled_at,
                is_path: is_path_list_var(name, &d.value),
            }),
    );
    out.sort_by(|a, b| {
        a.disabled
            .cmp(&b.disabled)
            .then_with(|| {
                if a.disabled {
                    a.disabled_at.cmp(&b.disabled_at)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

pub fn matches(v: &VarView, query: &str) -> bool {
    matches_text(&v.name, &v.value, query)
}

/// 大小写不敏感地判断名称或值是否包含 query。
pub fn matches_text(name: &str, value: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let q = query.to_lowercase();
    name.to_lowercase().contains(&q) || value.to_lowercase().contains(&q)
}

/// 敏感值遮挡时只按遮挡后的显示文本匹配，展开显示后才匹配完整值。
pub fn matches_visible(v: &VarView, query: &str, masked: bool) -> bool {
    if !masked {
        return matches(v, query);
    }
    matches_text(&v.name, &mask_value(&v.value), query)
}

/// 搜索导航的一个跳转点。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchHit {
    /// 环境变量页的一个变量（名称和值都命中时仍只算一个）。
    Var { scope: Scope, name: String },
    /// Path 页某个 PATH 变量中的一项。
    PathItem { scope: Scope, name: String, index: usize },
}

/// 大小写不敏感地找出 `query` 在 `text` 中的所有不重叠命中（字节区间）。
pub fn highlight_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let q: String = query.chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() {
        return Vec::new();
    }
    let mut lower = String::with_capacity(text.len());
    // 每个原字符在用小写形式表示的字符串中占用的区间：(lower_start, lower_end, orig_start, orig_end)
    let mut bounds: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (i, c) in text.char_indices() {
        let start = lower.len();
        for lc in c.to_lowercase() {
            lower.push(lc);
        }
        bounds.push((start, lower.len(), i, i + c.len_utf8()));
    }
    lower
        .match_indices(&q)
        .map(|(ms, m)| {
            let me = ms + m.len();
            let start = bounds
                .iter()
                .find(|b| b.0 <= ms && ms < b.1)
                .map_or(text.len(), |b| b.2);
            let end = bounds
                .iter()
                .find(|b| b.0 < me && me <= b.1)
                .map_or(text.len(), |b| b.3);
            start..end
        })
        .collect()
}

/// 敏感值遮挡（与旧插件一致）：长度 > 10 时显示前一半 + `...`，否则原样显示。
pub fn mask_value(value: &str) -> String {
    let n = value.chars().count();
    if n > 10 {
        let keep = n.div_ceil(2);
        format!("{}...", value.chars().take(keep).collect::<String>())
    } else {
        value.to_string()
    }
}

// ------------------------------------------------------------ 路径检测

/// 路径状态缓存（按展开后的路径），避免每帧访问文件系统。刷新时清空。
#[derive(Default)]
pub struct PathCache(RefCell<HashMap<String, PathKind>>);

impl PathCache {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// 展开 `%VAR%` 后的路径文本（按作用域区分）。
    pub fn expand_for(snap: &Snapshot, scope: Scope, raw: &str) -> String {
        snap.expand_for(scope, clean_path(raw))
    }

    pub fn kind_expanded(&self, expanded: &str) -> PathKind {
        if expanded.trim().is_empty() {
            return PathKind::Missing;
        }
        if let Some(k) = self.0.borrow().get(expanded) {
            return *k;
        }
        let k = path_kind(expanded);
        self.0.borrow_mut().insert(expanded.to_string(), k);
        k
    }

    pub fn kind_for(&self, snap: &Snapshot, scope: Scope, raw: &str) -> PathKind {
        let expanded = Self::expand_for(snap, scope, raw);
        self.kind_expanded(&expanded)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CheckItem {
    /// 值本身是一个路径的普通变量
    Var { name: String, value: String },
    /// Path 类变量中的一项（记录原始列表下标，避免同名重复项被连带误删）
    PathItem { name: String, index: usize, item: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub scope: Scope,
    pub item: CheckItem,
    pub selected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GlobalCheck {
    pub total: usize,
    pub exist: usize,
    pub missing: Vec<Candidate>,
    /// 同一变量内重复出现的路径（写作差异经展开与规范化后视为相同）
    pub duplicates: Vec<Candidate>,
}

/// 检测两个作用域中可确定判定的 Windows 绝对路径（不含禁用变量）。
/// - 跳过相对路径、POSIX 路径、连接串、含未展开 `%VAR%` 的值，避免误报；
/// - 整变量删除（`CheckItem::Var`）默认不勾选，防止误删整个环境变量；
/// - 重复路径只保留首次出现，标记后续重复项（缺失项统一归入 `missing`）。
pub fn global_check(snap: &Snapshot, kind: impl Fn(&str) -> PathKind) -> GlobalCheck {
    let mut out = GlobalCheck::default();
    for scope in Scope::ALL {
        for v in snap.vars(scope) {
            if is_path_list_var(&v.name, &v.value) {
                let mut seen = std::collections::HashSet::new();
                for (index, item) in split_path_value(&v.value).into_iter().enumerate() {
                    let expanded = PathCache::expand_for(snap, scope, &item);
                    if !is_checkable_windows_path(&expanded) {
                        continue;
                    }
                    let repeated = !seen.insert(dedupe_key(&expanded));
                    out.total += 1;
                    if kind(&expanded) == PathKind::Missing {
                        out.missing.push(Candidate {
                            scope,
                            item: CheckItem::PathItem { name: v.name.clone(), index, item },
                            selected: true,
                        });
                    } else {
                        out.exist += 1;
                        if repeated {
                            out.duplicates.push(Candidate {
                                scope,
                                item: CheckItem::PathItem { name: v.name.clone(), index, item },
                                selected: true,
                            });
                        }
                    }
                }
            } else if !is_url(&v.value) {
                let expanded = PathCache::expand_for(snap, scope, &v.value);
                if !is_checkable_windows_path(&expanded) {
                    continue;
                }
                out.total += 1;
                if kind(&expanded) == PathKind::Missing {
                    out.missing.push(Candidate {
                        scope,
                        item: CheckItem::Var { name: v.name.clone(), value: v.value.clone() },
                        selected: false,
                    });
                } else {
                    out.exist += 1;
                }
            }
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Removal {
    pub system: Vec<EnvOp>,
    pub user: Vec<EnvOp>,
    pub vars: usize,
    pub items: usize,
    /// 删除后会变空而被跳过的 Path 变量
    pub skipped: Vec<String>,
}

/// 把选中的检测结果转换为注册表操作。Path 变量删到为空时跳过，避免清空 PATH。
pub fn removal_ops(snap: &Snapshot, list: &[Candidate]) -> Removal {
    let mut out = Removal::default();
    for scope in Scope::ALL {
        let mut ops = Vec::new();
        let mut per_var: Vec<(String, Vec<(usize, String)>)> = Vec::new();
        for c in list.iter().filter(|c| c.selected && c.scope == scope) {
            match &c.item {
                CheckItem::Var { name, .. } => {
                    ops.push(EnvOp::delete(name.clone()));
                    out.vars += 1;
                }
                CheckItem::PathItem { name, index, item } => {
                    match per_var.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                        Some((_, items)) => items.push((*index, item.clone())),
                        None => per_var.push((name.clone(), vec![(*index, item.clone())])),
                    }
                }
            }
        }
        for (name, remove) in per_var {
            let Some(cur) = snap.find(scope, &name) else { continue };
            let before = split_path_value(&cur.value);
            let mut keep = Vec::with_capacity(before.len());
            for (i, s) in before.iter().enumerate() {
                let matched = remove.iter().any(|(idx, val)| *idx == i && val == s);
                if !matched {
                    keep.push(s.clone());
                }
            }
            if keep.is_empty() {
                out.skipped.push(name);
                continue;
            }
            let removed_count = before.len() - keep.len();
            if removed_count == 0 {
                continue;
            }
            out.items += removed_count;
            ops.push(EnvOp::set_with_expand(
                cur.name.clone(),
                keep.join(";"),
                cur.expand.then_some(true),
            ));
        }
        match scope {
            Scope::System => out.system = ops,
            Scope::User => out.user = ops,
        }
    }
    out
}

/// Path 编辑列表是否有未保存修改。
pub fn path_dirty(items: &[String], original: &str) -> bool {
    items.join(";") != split_path_value(original).join(";")
}

/// 保存用：去空白、去空项后拼接。
pub fn join_path_items(items: &[String]) -> String {
    items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(";")
}

/// 复制名称时 `NAME (1)`、`NAME (2)`…… 取第一个不重复的。
pub fn copy_name(base: &str, exists: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|i| format!("{base} ({i})"))
        .find(|n| !exists(n))
        .unwrap_or_else(|| base.to_string())
}

/// 相对时间（刚刚 / N 分钟前 / N 小时前 / N 天前），超过 30 天显示日期。
pub fn relative_time(ms: i64, now: i64) -> String {
    let d = (now - ms).max(0) / 1000;
    match d {
        0..60 => crate::t!("core-just-now").into(),
        60..3600 => crate::t!("core-minutes-ago", n = d / 60),
        3600..86400 => crate::t!("core-hours-ago", n = d / 3600),
        86400..2_592_000 => crate::t!("core-days-ago", n = d / 86400),
        _ => full_time(ms),
    }
}

pub fn full_time(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// 解析 `KEY=VALUE` 快捷输入。
pub fn parse_kv(s: &str) -> Option<(String, String)> {
    let (k, v) = s.split_once('=')?;
    let k = k.trim();
    if k.is_empty() {
        return None;
    }
    Some((k.to_string(), v.trim().to_string()))
}

// ------------------------------------------------------------ 备用值

fn find_alt_key(map: &std::collections::BTreeMap<String, Vec<AltValue>>, name: &str) -> Option<String> {
    let target = name.trim();
    if map.contains_key(target) {
        return Some(target.to_string());
    }
    map.keys()
        .find(|k| k.eq_ignore_ascii_case(target))
        .cloned()
}

pub fn alternatives<'a>(data: &'a AppData, scope: Scope, name: &str) -> &'a [AltValue] {
    let map = data.alternatives.get(scope);
    let Some(key) = find_alt_key(map, name) else {
        return &[];
    };
    map.get(&key).map(Vec::as_slice).unwrap_or(&[])
}

/// 添加备用值：同值去重并移到最前，最多保留 20 条。note 为 None 时保留原备注。
pub fn add_alternative(data: &mut AppData, scope: Scope, name: &str, value: &str, note: Option<&str>) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    let map = data.alternatives.get_mut(scope);
    let key = find_alt_key(map, name).unwrap_or_else(|| name.to_string());
    let list = map.entry(key).or_default();
    let old_note = list.iter().find(|a| a.value == value).map(|a| a.note.clone());
    list.retain(|a| a.value != value);
    list.insert(
        0,
        AltValue {
            value: value.to_string(),
            note: note.map(String::from).or(old_note).unwrap_or_default(),
            added_at: Some(now_ms()),
        },
    );
    list.truncate(MAX_ALTERNATIVES);
}

pub fn remove_alternative(data: &mut AppData, scope: Scope, name: &str, value: &str) {
    let map = data.alternatives.get_mut(scope);
    let Some(key) = find_alt_key(map, name) else { return };
    if let Some(list) = map.get_mut(&key) {
        list.retain(|a| a.value != value);
        if list.is_empty() {
            map.remove(&key);
        }
    }
}

pub fn set_alternative_note(data: &mut AppData, scope: Scope, name: &str, value: &str, note: &str) {
    let map = data.alternatives.get_mut(scope);
    let Some(key) = find_alt_key(map, name) else { return };
    if let Some(list) = map.get_mut(&key)
        && let Some(a) = list.iter_mut().find(|a| a.value == value)
    {
        a.note = note.trim().to_string();
    }
}

pub fn move_alternatives(data: &mut AppData, scope: Scope, from: &str, to: &str) {
    if from == to {
        return;
    }
    let map = data.alternatives.get_mut(scope);
    let Some(from_key) = find_alt_key(map, from) else { return };
    if let Some(list) = map.remove(&from_key) {
        if let Some(to_key) = find_alt_key(map, to) {
            map.remove(&to_key);
        }
        map.insert(to.to_string(), list);
    }
}

pub fn remove_all_alternatives(data: &mut AppData, scope: Scope, name: &str) {
    data.alternatives
        .get_mut(scope)
        .retain(|k, _| !k.eq_ignore_ascii_case(name.trim()));
}

/// 删除禁用记录（不区分大小写）。
pub fn remove_disabled(data: &mut AppData, scope: Scope, name: &str) {
    data.disabled.get_mut(scope).retain(|k, _| !k.eq_ignore_ascii_case(name));
}

/// 写入禁用记录：先忽略大小写清除旧键，避免同作用域出现不同大小写的重复禁用项。
pub fn set_disabled(data: &mut AppData, scope: Scope, name: &str, value: String) {
    remove_disabled(data, scope, name);
    data.disabled.get_mut(scope).insert(
        name.to_string(),
        DisabledVar {
            value,
            disabled_at: now_ms(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::DisabledVar;
    use crate::core::registry::RegVar;

    #[test]
    fn merge_and_sort() {
        let rv = |n: &str, v: &str| RegVar { name: n.into(), value: v.into(), expand: false };
        let snap = Snapshot {
            system: vec![],
            user: vec![rv("b", "1"), rv("A", "2"), rv("X", "reg")],
            ..Default::default()
        };
        let mut data = AppData::default();
        // 注册表中已存在的 X 不应被本地旧禁用记录遮蔽
        data.disabled.user.insert("x".into(), DisabledVar { value: "local".into(), disabled_at: 2 });
        data.disabled.user.insert("Z".into(), DisabledVar { value: "z".into(), disabled_at: 1 });
        let names: Vec<_> = merged_vars(&snap, &data, Scope::User)
            .into_iter()
            .map(|v| (v.name, v.value, v.disabled))
            .collect();
        assert_eq!(
            names,
            vec![
                ("A".into(), "2".into(), false),
                ("b".into(), "1".into(), false),
                ("X".into(), "reg".into(), false),
                ("Z".into(), "z".into(), true),
            ]
        );
    }

    #[test]
    fn visible_match_respects_mask() {
        let v = VarView {
            scope: Scope::User,
            name: "API_TOKEN".into(),
            value: "abcdefghijkl-secret".into(),
            disabled: false,
            disabled_at: 0,
            is_path: false,
        };
        assert!(!matches_visible(&v, "secret", true));
        assert!(matches_visible(&v, "secret", false));
        assert!(matches_visible(&v, "abcdef", true));
        assert!(matches_visible(&v, "token", true));
    }

    #[test]
    fn highlight_ranges_ci() {
        assert_eq!(highlight_ranges("Path;path;PATH", "path"), vec![0..4, 5..9, 10..14]);
        assert_eq!(highlight_ranges("中文Abc中文abc", "ABC"), vec![6..9, 15..18]);
        assert!(highlight_ranges("", "x").is_empty());
        assert!(highlight_ranges("abc", "").is_empty());
    }

    #[test]
    fn kv_and_mask() {
        assert_eq!(parse_kv(" A = b=c "), Some(("A".into(), "b=c".into())));
        assert_eq!(parse_kv("=x"), None);
        assert_eq!(mask_value("abcdefghijkl"), "abcdef...");
        assert_eq!(mask_value("abc"), "abc");
    }

    #[test]
    fn check_and_remove() {
        let rv = |n: &str, v: &str| RegVar { name: n.into(), value: v.into(), expand: false };
        let snap = Snapshot {
            system: vec![
                rv("Path", r"C:\ok;C:\gone;C:\gone;C:\gone2"),
                rv("ONLY", r"C:\gone;C:\gone2"),
            ],
            user: vec![
                rv("HOME_DIR", r"C:\gone"),
                rv("URL", "https://a.com/x"),
                rv("N", "1"),
                rv("DOMAIN_USER", r"CORP\alice"),
                rv("POSIX_PATH", "/usr/bin"),
                rv("TILDE", "~/.config"),
                rv("DB_CONN", r"Server=host\inst;Database=app"),
                rv("DYNAMIC", r"%UNSET_DYNAMIC_VAR%\bin"),
            ],
            ..Default::default()
        };
        let kind = |s: &str| if s.contains("gone") { PathKind::Missing } else { PathKind::Dir };
        let mut c = global_check(&snap, kind);
        // 仅检测 Windows 绝对路径：Path(4) + ONLY(2) + HOME_DIR(1) = 7；其余非绝对路径/连接串/未展开变量均不误报
        assert_eq!((c.total, c.exist, c.missing.len()), (7, 1, 6));
        // 整变量删除默认不勾选
        let var_cand = c
            .missing
            .iter()
            .find(|x| matches!(&x.item, CheckItem::Var { name, .. } if name == "HOME_DIR"))
            .unwrap();
        assert!(!var_cand.selected);
        // 取消勾选重复的第二个 C:\gone，并手动勾选 HOME_DIR
        for item in &mut c.missing {
            match &item.item {
                CheckItem::PathItem { name, index, .. } if name == "Path" && *index == 2 => {
                    item.selected = false;
                }
                CheckItem::Var { name, .. } if name == "HOME_DIR" => {
                    item.selected = true;
                }
                _ => {}
            }
        }
        let r = removal_ops(&snap, &c.missing);
        // 未勾选的重复项 C:\gone（index=2）保留，只删除被勾选的 index=1 和 index=3
        assert_eq!(r.system, vec![EnvOp::set("Path", r"C:\ok;C:\gone")]);
        assert_eq!(r.user, vec![EnvOp::delete("HOME_DIR")]);
        assert_eq!((r.vars, r.items, r.skipped.clone()), (1, 2, vec!["ONLY".to_string()]));
    }

    #[test]
    fn global_check_duplicates() {
        let rv = |n: &str, v: &str| RegVar { name: n.into(), value: v.into(), expand: false };
        let snap = Snapshot {
            system: vec![
                rv("SYS", r"C:\Windows"),
                rv(
                    "Path",
                    r"C:\ok;c:/OK/;%SYS%\bin;C:\Windows\bin;C:\gone;C:\gone",
                ),
            ],
            ..Default::default()
        };
        let kind = |s: &str| if s.contains("gone") { PathKind::Missing } else { PathKind::Dir };
        let c = global_check(&snap, kind);
        let dup_idx: Vec<usize> = c
            .duplicates
            .iter()
            .map(|x| match &x.item {
                CheckItem::PathItem { index, .. } => *index,
                _ => unreachable!(),
            })
            .collect();
        // index 1 与 index 0 仅大小写/斜杠不同；index 3 与 index 2 变量展开后相同
        assert_eq!(dup_idx, vec![1, 3]);
        // 两个 C:\gone 归入缺失项，不重复算作重复项
        assert_eq!(c.missing.len(), 2);
        // Path 中 4 条存在 + 普通变量 SYS 本身 1 条
        assert_eq!(c.exist, 5);
    }

    #[test]
    fn path_helpers() {
        let items = vec!["a".to_string(), " b ".to_string(), String::new()];
        assert!(path_dirty(&items, "a;b"));
        assert_eq!(join_path_items(&items), "a;b");
        assert!(!path_dirty(&["a".into(), "b".into()], "a; b;"));
        assert_eq!(copy_name("S", |n| n == "S (1)"), "S (2)");
        assert_eq!(relative_time(0, 30_000), "刚刚");
        assert_eq!(relative_time(0, 7_200_000), "2 小时前");
    }

    #[test]
    fn alternatives_ops() {
        let mut d = AppData::default();
        add_alternative(&mut d, Scope::User, "K", "1", Some("one"));
        add_alternative(&mut d, Scope::User, "K", "2", None);
        add_alternative(&mut d, Scope::User, "K", "1", None);
        let l = alternatives(&d, Scope::User, "K");
        assert_eq!(l[0].value, "1");
        assert_eq!(l[0].note, "one", "重复添加保留备注");
        assert_eq!(l.len(), 2);
        for i in 0..30 {
            add_alternative(&mut d, Scope::User, "K", &i.to_string(), None);
        }
        assert_eq!(alternatives(&d, Scope::User, "K").len(), MAX_ALTERNATIVES);
        move_alternatives(&mut d, Scope::User, "K", "K2");
        assert!(alternatives(&d, Scope::User, "K").is_empty());
        assert_eq!(alternatives(&d, Scope::User, "k2").len(), MAX_ALTERNATIVES);
        remove_alternative(&mut d, Scope::User, "k2", "29");
        assert_eq!(alternatives(&d, Scope::User, "K2")[0].value, "28");

        set_disabled(&mut d, Scope::User, "foo", "1".into());
        set_disabled(&mut d, Scope::User, "FOO", "2".into());
        assert_eq!(d.disabled.user.len(), 1);
        assert_eq!(d.disabled.user["FOO"].value, "2");
    }
}
