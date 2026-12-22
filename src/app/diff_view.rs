//! 差异视图：JSON 统一 diff 与 Path 变量逐项 diff。
//!
//! 视觉参考 Winc：在卡片底色上叠一层很淡的新增/删除色作为行底色，改动字符再深一层，
//! 左侧色条标出行的类型，同时显示旧/新行号。

use cpui::{Align, Color, Ui};

use crate::core::backup::PathVarDiff;
use crate::core::diff::{DiffRow, PathStatus, RowKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Equal,
    Add,
    Remove,
    Fold,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub highlight: bool,
}

pub struct ULine {
    pub kind: LineKind,
    pub text: String,
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
    pub segments: Vec<Segment>,
}

fn push_segment(segments: &mut Vec<Segment>, text: &str, highlight: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = segments.last_mut() {
        if last.highlight == highlight {
            last.text.push_str(text);
            return;
        }
    }
    segments.push(Segment {
        text: text.to_string(),
        highlight,
    });
}

/// 比较一对修改行的字符，只保留 `old_side` 一侧的内容并标出改动字符。
fn changed_segments(old: &str, new: &str, old_side: bool) -> Vec<Segment> {
    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_chars(old, new);
    let mut out = Vec::new();
    for change in diff.iter_all_changes() {
        let changed = match (old_side, change.tag()) {
            (_, ChangeTag::Equal) => false,
            (true, ChangeTag::Delete) => true,
            (false, ChangeTag::Insert) => true,
            _ => continue,
        };
        push_segment(&mut out, change.value(), changed);
    }
    out
}

fn plain_line(
    kind: LineKind,
    text: String,
    old_no: Option<usize>,
    new_no: Option<usize>,
) -> ULine {
    let segments = vec![Segment {
        text: text.clone(),
        highlight: false,
    }];
    ULine {
        kind,
        text,
        old_no,
        new_no,
        segments,
    }
}

/// 把分栏 DiffRow 转为统一视图的显示行（Modify 拆成 -/+ 两行）。
pub fn unified_rows(rows: &[DiffRow]) -> Vec<ULine> {
    let mut out = Vec::new();
    for r in rows {
        match r.kind {
            RowKind::Equal => {
                if let Some((no, s)) = &r.right {
                    let old_no = r.left.as_ref().map(|(n, _)| *n);
                    out.push(plain_line(LineKind::Equal, s.clone(), old_no, Some(*no)));
                }
            }
            RowKind::Add => {
                if let Some((no, s)) = &r.right {
                    out.push(plain_line(LineKind::Add, s.clone(), None, Some(*no)));
                }
            }
            RowKind::Remove => {
                if let Some((no, s)) = &r.left {
                    out.push(plain_line(LineKind::Remove, s.clone(), Some(*no), None));
                }
            }
            RowKind::Modify => {
                match (&r.left, &r.right) {
                    (Some((no, old)), Some((new_no, new))) => {
                        let old_segments = changed_segments(old, new, true);
                        out.push(ULine {
                            kind: LineKind::Remove,
                            text: old.clone(),
                            old_no: Some(*no),
                            new_no: None,
                            segments: old_segments,
                        });
                        let new_segments = changed_segments(old, new, false);
                        out.push(ULine {
                            kind: LineKind::Add,
                            text: new.clone(),
                            old_no: None,
                            new_no: Some(*new_no),
                            segments: new_segments,
                        });
                    }
                    (Some((no, old)), None) => {
                        out.push(plain_line(LineKind::Remove, old.clone(), Some(*no), None));
                    }
                    (None, Some((no, new))) => {
                        out.push(plain_line(LineKind::Add, new.clone(), None, Some(*no)));
                    }
                    (None, None) => {}
                }
            }
            RowKind::Fold => out.push(ULine {
                kind: LineKind::Fold,
                text: crate::t!("app-diff-folded", count = r.folded),
                old_no: None,
                new_no: None,
                segments: Vec::new(),
            }),
        }
    }
    out
}

/// 叠在卡片底色上的柔和色：依次用于行底色、改动字符底色、左侧边条。
fn shades(card: Color, color: Color, dark: bool) -> (Color, Color, Color) {
    let [line, word, edge] = if dark {
        [0.18, 0.36, 0.58]
    } else {
        [0.10, 0.24, 0.52]
    };
    (card.mix(color, line), card.mix(color, word), card.mix(color, edge))
}

/// 虚拟列表渲染统一 diff。
pub fn diff_view(ui: &mut Ui<'_>, rows: &[DiffRow], height: f32) {
    let t = ui.theme();
    let lines = unified_rows(rows);
    if lines.is_empty() {
        ui.text(crate::t!("app-diff-none")).muted().text_sm();
        return;
    }
    let dark = t.is_dark();
    let card = t.surface;
    let (add_line, add_word, add_edge) = shades(card, t.success, dark);
    let (del_line, del_word, del_edge) = shades(card, t.danger, dark);
    let none_edge = Color::hex(0).alpha(0.0);
    let n = lines.len();
    ui.list(n)
        .row_height(22)
        .h(height)
        .bordered()
        .rounded_md()
        .show(|ui, i| {
            let l = &lines[i];
            if l.kind == LineKind::Fold {
                ui.row()
                    .w_fill()
                    .h_fill()
                    .px(8)
                    .gap(6)
                    .items_center()
                    .bg(t.muted)
                    .children(|ui| {
                        ui.text("⋯").mono().text_sm().muted();
                        ui.text(&l.text).text_sm().muted();
                    });
                return;
            }
            let (line_bg, word_bg, edge, sign, sign_color) = match l.kind {
                LineKind::Add => (Some(add_line), Some(add_word), add_edge, "+", t.success),
                LineKind::Remove => (Some(del_line), Some(del_word), del_edge, "-", t.danger),
                _ => (None, None, none_edge, " ", t.muted_foreground),
            };
            let text_color = t.foreground;
            let old_no = l.old_no.map(|n| n.to_string()).unwrap_or_default();
            let new_no = l.new_no.map(|n| n.to_string()).unwrap_or_default();
            let row = ui.row().w_fill().h_fill().items_center();
            let row = match line_bg {
                Some(bg) => row.bg(bg),
                None => row,
            };
            row.children(|ui| {
                ui.column().w(3).h_fill().bg(edge);
                ui.text(old_no)
                    .mono()
                    .text_sm()
                    .tabular_nums(true)
                    .text_color(t.muted_foreground)
                    .text_align(Align::End)
                    .w(34);
                ui.text(new_no)
                    .mono()
                    .text_sm()
                    .tabular_nums(true)
                    .text_color(t.muted_foreground)
                    .text_align(Align::End)
                    .w(34);
                ui.text(sign)
                    .mono()
                    .text_sm()
                    .font_bold()
                    .text_color(sign_color)
                    .text_align(Align::Center)
                    .w(18);
                ui.rich_text::<()>(|r| {
                    for seg in &l.segments {
                        let run = r.text(&seg.text).mono().text_color(text_color);
                        if seg.highlight {
                            if let Some(wb) = word_bg {
                                drop(run.bg(wb));
                            } else {
                                drop(run);
                            }
                        } else {
                            drop(run);
                        }
                    }
                })
                .text_sm()
                .truncate()
                .selectable()
                .w_fill();
            });
        });
}

fn path_row(
    ui: &mut Ui<'_>,
    t: cpui::Theme,
    path: &str,
    status: PathStatus,
    dark: bool,
) {
    let card = t.surface;
    let (bg, edge, sign, sign_color, text_color) = match status {
        PathStatus::Added => {
            let (line, _, edge) = shades(card, t.success, dark);
            (Some(line), edge, "+", t.success, t.foreground)
        }
        PathStatus::Removed => {
            let (line, _, edge) = shades(card, t.danger, dark);
            (Some(line), edge, "-", t.danger, t.foreground)
        }
        PathStatus::Unchanged => (None, Color::hex(0).alpha(0.0), " ", t.muted_foreground, t.muted_foreground),
    };
    let row = ui.row().w_fill().items_center().rounded(t.radius_sm);
    let row = match bg {
        Some(bg) => row.bg(bg),
        None => row,
    };
    row.children(|ui| {
        ui.column().w(3).min_h(22).bg(edge);
        ui.text(sign)
            .mono()
            .text_sm()
            .font_bold()
            .text_color(sign_color)
            .text_align(Align::Center)
            .w(18);
        ui.text(path)
            .mono()
            .text_sm()
            .selectable()
            .truncate()
            .text_color(text_color)
            .w_fill();
    });
}

/// Path 类变量的逐项差异。
pub fn path_diff_view(ui: &mut Ui<'_>, diffs: &[PathVarDiff], height: f32) {
    let t = ui.theme();
    if diffs.is_empty() {
        ui.text(crate::t!("app-diff-path-none")).text_sm().muted();
        return;
    }
    let dark = t.is_dark();
    ui.scroll()
        .w_fill()
        .h(height)
        .bordered()
        .rounded(t.radius)
        .p(8)
        .children(|ui| {
            ui.column().w_fill().gap(10).children(|ui| {
                for d in diffs {
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            ui.badge(d.scope.label()).primary();
                            ui.text(&d.name).mono().font_semibold();
                            if d.added > 0 {
                                ui.badge(format!("+{}", d.added)).success();
                            }
                            if d.removed > 0 {
                                ui.badge(format!("-{}", d.removed)).danger();
                            }
                        });
                        let mut unchanged = 0usize;
                        for r in &d.rows {
                            if r.status == PathStatus::Unchanged {
                                unchanged += 1;
                                continue;
                            }
                            path_row(ui, t, &r.path, r.status, dark);
                        }
                        if unchanged > 0 {
                            ui.text(crate::t!("app-diff-path-rest", count = unchanged))
                                .text_sm()
                                .muted();
                        }
                    });
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::diff::diff_lines;

    #[test]
    fn unified_rows_keep_lines_and_marks() {
        let d = diff_lines("a = 1\nb = 2", "a = 2\nb = 2");
        let rows = unified_rows(&d.rows);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].kind, LineKind::Remove);
        assert_eq!(rows[0].old_no, Some(1));
        assert!(rows[0].segments.iter().any(|s| s.highlight && s.text.contains('1')));
        assert_eq!(rows[1].kind, LineKind::Add);
        assert_eq!(rows[1].new_no, Some(1));
        assert!(rows[1].segments.iter().any(|s| s.highlight && s.text.contains('2')));
        assert_eq!(rows[2].kind, LineKind::Equal);
        assert_eq!((rows[2].old_no, rows[2].new_no), (Some(2), Some(2)));
    }
}
