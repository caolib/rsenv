//! 行级 diff、JSON 规范化（排序键、去掉 exportTime）与 Path 项对比。

use serde_json::Value;
use similar::{Algorithm, DiffTag, capture_diff_slices};

/// 递归按键排序输出的 2 空格缩进 JSON（与 serde_json Map 是否保序无关）。
pub fn canonical_pretty(v: &Value) -> String {
    let mut out = String::new();
    write_value(v, 0, &mut out);
    out
}

fn write_value(v: &Value, indent: usize, out: &mut String) {
    let pad = |n: usize, out: &mut String| out.extend(std::iter::repeat_n(' ', n * 2));
    match v {
        Value::Object(m) if !m.is_empty() => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push_str("{\n");
            for (i, k) in keys.iter().enumerate() {
                pad(indent + 1, out);
                out.push_str(&Value::String((*k).clone()).to_string());
                out.push_str(": ");
                write_value(&m[*k], indent + 1, out);
                if i + 1 < keys.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            pad(indent, out);
            out.push('}');
        }
        Value::Array(a) if !a.is_empty() => {
            out.push_str("[\n");
            for (i, item) in a.iter().enumerate() {
                pad(indent + 1, out);
                write_value(item, indent + 1, out);
                if i + 1 < a.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            pad(indent, out);
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// 用于判重的规范化键：去掉顶层 exportTime，紧凑 + 排序键。
pub fn compare_key(v: &Value) -> String {
    let mut c = v.clone();
    if let Value::Object(m) = &mut c {
        m.remove("exportTime");
    }
    canonical_pretty(&c)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Equal,
    Add,
    Remove,
    Modify,
    /// 折叠的未变化行
    Fold,
}

/// 分栏视图的一行。统一视图可由同一数据渲染（Modify 拆成 -/+ 两行）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: RowKind,
    pub left: Option<(usize, String)>,
    pub right: Option<(usize, String)>,
    /// Fold 行包含的行数
    pub folded: usize,
}

#[derive(Clone, Debug, Default)]
pub struct LineDiff {
    pub rows: Vec<DiffRow>,
    pub added: usize,
    pub removed: usize,
}

impl LineDiff {
    pub fn is_empty(&self) -> bool {
        self.added == 0 && self.removed == 0
    }

    /// 只保留变化附近 `context` 行，其余折叠。
    pub fn folded(&self, context: usize) -> Vec<DiffRow> {
        let n = self.rows.len();
        let mut keep = vec![false; n];
        for (i, r) in self.rows.iter().enumerate() {
            if r.kind != RowKind::Equal {
                let lo = i.saturating_sub(context);
                let hi = (i + context + 1).min(n);
                keep[lo..hi].iter_mut().for_each(|k| *k = true);
            }
        }
        let mut out = Vec::new();
        let mut i = 0;
        while i < n {
            if keep[i] {
                out.push(self.rows[i].clone());
                i += 1;
            } else {
                let start = i;
                while i < n && !keep[i] {
                    i += 1;
                }
                out.push(DiffRow {
                    kind: RowKind::Fold,
                    left: None,
                    right: None,
                    folded: i - start,
                });
            }
        }
        out
    }
}

pub fn diff_lines(old: &str, new: &str) -> LineDiff {
    let a: Vec<&str> = if old.is_empty() { Vec::new() } else { old.lines().collect() };
    let b: Vec<&str> = if new.is_empty() { Vec::new() } else { new.lines().collect() };
    let ops = capture_diff_slices(Algorithm::Myers, &a, &b);
    let mut d = LineDiff::default();
    let line = |v: &[&str], i: usize| Some((i + 1, v[i].to_string()));
    for op in ops {
        let (tag, ra, rb) = op.as_tag_tuple();
        match tag {
            DiffTag::Equal => {
                for (i, j) in ra.zip(rb) {
                    d.rows.push(DiffRow { kind: RowKind::Equal, left: line(&a, i), right: line(&b, j), folded: 0 });
                }
            }
            DiffTag::Delete => {
                for i in ra {
                    d.removed += 1;
                    d.rows.push(DiffRow { kind: RowKind::Remove, left: line(&a, i), right: None, folded: 0 });
                }
            }
            DiffTag::Insert => {
                for j in rb {
                    d.added += 1;
                    d.rows.push(DiffRow { kind: RowKind::Add, left: None, right: line(&b, j), folded: 0 });
                }
            }
            DiffTag::Replace => {
                let (la, lb) = (ra.len(), rb.len());
                d.removed += la;
                d.added += lb;
                let (mut ia, mut ib) = (ra, rb);
                for _ in 0..la.max(lb) {
                    let l = ia.next().and_then(|i| line(&a, i));
                    let r = ib.next().and_then(|j| line(&b, j));
                    let kind = match (&l, &r) {
                        (Some(_), Some(_)) => RowKind::Modify,
                        (Some(_), None) => RowKind::Remove,
                        _ => RowKind::Add,
                    };
                    d.rows.push(DiffRow { kind, left: l, right: r, folded: 0 });
                }
            }
        }
    }
    d
}

/// 按行比较新旧路径列表，供双栏 diff 视图复用。
pub fn diff_path_items(old: &[String], new: &[String]) -> LineDiff {
    diff_lines(&old.join("\n"), &new.join("\n"))
}

pub fn diff_json(old: &Value, new: &Value) -> LineDiff {
    diff_lines(&canonical_pretty(old), &canonical_pretty(new))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathStatus {
    Added,
    Removed,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathDiffRow {
    pub path: String,
    pub status: PathStatus,
}

/// 按新列表顺序列出路径，再补上被删除的项。比较不区分大小写。
pub fn diff_paths(old: &[String], new: &[String]) -> Vec<PathDiffRow> {
    let key = |s: &String| s.trim().to_lowercase();
    let old_keys: std::collections::HashSet<String> = old.iter().map(key).collect();
    let new_keys: std::collections::HashSet<String> = new.iter().map(key).collect();
    let mut rows: Vec<PathDiffRow> = new
        .iter()
        .map(|p| PathDiffRow {
            path: p.clone(),
            status: if old_keys.contains(&key(p)) { PathStatus::Unchanged } else { PathStatus::Added },
        })
        .collect();
    rows.extend(old.iter().filter(|p| !new_keys.contains(&key(p))).map(|p| PathDiffRow {
        path: p.clone(),
        status: PathStatus::Removed,
    }));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_sorts_keys() {
        let a = json!({"b": 1, "a": {"d": [1, 2], "c": null}});
        assert_eq!(
            canonical_pretty(&a),
            "{\n  \"a\": {\n    \"c\": null,\n    \"d\": [\n      1,\n      2\n    ]\n  },\n  \"b\": 1\n}"
        );
        assert_eq!(compare_key(&json!({"exportTime": "x", "v": 1})), compare_key(&json!({"v": 1})));
    }

    #[test]
    fn line_diff_counts() {
        let d = diff_lines("a\nb\nc\nd", "a\nB\nc\nd\ne");
        assert_eq!((d.added, d.removed), (2, 1));
        assert_eq!(d.rows[1].kind, RowKind::Modify);
        assert_eq!(d.rows.last().unwrap().kind, RowKind::Add);
        assert!(diff_lines("x", "x").is_empty());
    }

    #[test]
    fn folding() {
        let old: String = (0..20).map(|i| format!("l{i}\n")).collect();
        let new = old.replace("l10\n", "X\n");
        let rows = diff_lines(&old, &new).folded(2);
        assert_eq!(rows[0].kind, RowKind::Fold);
        assert_eq!(rows[0].folded, 8);
        assert_eq!(rows.iter().filter(|r| r.kind == RowKind::Modify).count(), 1);
        assert_eq!(rows.last().unwrap().kind, RowKind::Fold);
    }

    #[test]
    fn path_items_line_diff() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let d = diff_path_items(&s(&["A", "b"]), &s(&["A", "c", "d"]));
        assert_eq!((d.added, d.removed), (2, 1));
    }

    #[test]
    fn path_rows() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let rows = diff_paths(&s(&["A", "b"]), &s(&["a", "c"]));
        assert_eq!(rows[0].status, PathStatus::Unchanged);
        assert_eq!(rows[1].status, PathStatus::Added);
        assert_eq!(rows[2], PathDiffRow { path: "b".into(), status: PathStatus::Removed });
    }
}
