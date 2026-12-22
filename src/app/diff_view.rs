//! 差异视图：JSON 双栏 diff 与 Path 变量逐项 diff。
//!
//! 参考 Winc 的配色：在卡片底色上叠一层很淡的新增/删除色作为行底色，改动字符再深一层，
//! 左右两侧各有行号与色条。左侧为当前配置，右侧为备份内容。

use cpui::{Align, Color, Ui};

use crate::core::backup::PathVarDiff;
use crate::core::diff::{DiffRow, PathStatus, RowKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub highlight: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    Equal,
    Add,
    Remove,
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub no: usize,
    pub segments: Vec<Segment>,
    pub kind: CellKind,
}

/// 双栏视图的一行：左右各一个单元格，或一条折叠提示。
pub struct SplitRow {
    pub fold: Option<usize>,
    pub left: Option<Cell>,
    pub right: Option<Cell>,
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

fn plain_segments(text: &str) -> Vec<Segment> {
    vec![Segment {
        text: text.to_string(),
        highlight: false,
    }]
}

fn plain_cell(no: usize, text: &str, kind: CellKind) -> Cell {
    Cell {
        no,
        segments: plain_segments(text),
        kind,
    }
}

/// 将行级 diff 转为左右两栏的显示行。
pub fn split_rows(rows: &[DiffRow]) -> Vec<SplitRow> {
    let mut out = Vec::new();
    for r in rows {
        match r.kind {
            RowKind::Equal => {
                let left = r
                    .left
                    .as_ref()
                    .map(|(no, s)| plain_cell(*no, s, CellKind::Equal));
                let right = r
                    .right
                    .as_ref()
                    .map(|(no, s)| plain_cell(*no, s, CellKind::Equal));
                out.push(SplitRow {
                    fold: None,
                    left,
                    right,
                });
            }
            RowKind::Add => {
                let right = r
                    .right
                    .as_ref()
                    .map(|(no, s)| plain_cell(*no, s, CellKind::Add));
                out.push(SplitRow {
                    fold: None,
                    left: None,
                    right,
                });
            }
            RowKind::Remove => {
                let left = r
                    .left
                    .as_ref()
                    .map(|(no, s)| plain_cell(*no, s, CellKind::Remove));
                out.push(SplitRow {
                    fold: None,
                    left,
                    right: None,
                });
            }
            RowKind::Modify => match (&r.left, &r.right) {
                (Some((old_no, old)), Some((new_no, new))) => out.push(SplitRow {
                    fold: None,
                    left: Some(Cell {
                        no: *old_no,
                        segments: changed_segments(old, new, true),
                        kind: CellKind::Remove,
                    }),
                    right: Some(Cell {
                        no: *new_no,
                        segments: changed_segments(old, new, false),
                        kind: CellKind::Add,
                    }),
                }),
                (Some((old_no, old)), None) => out.push(SplitRow {
                    fold: None,
                    left: Some(plain_cell(*old_no, old, CellKind::Remove)),
                    right: None,
                }),
                (None, Some((new_no, new))) => out.push(SplitRow {
                    fold: None,
                    left: None,
                    right: Some(plain_cell(*new_no, new, CellKind::Add)),
                }),
                (None, None) => {}
            },
            RowKind::Fold => out.push(SplitRow {
                fold: Some(r.folded),
                left: None,
                right: None,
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

enum ViewRow {
    Line(usize),
    Fold { start: usize, count: usize },
    Unfold { start: usize, count: usize },
}

fn is_unchanged(row: &SplitRow) -> bool {
    row.fold.is_none()
        && matches!(row.left.as_ref(), Some(c) if c.kind == CellKind::Equal)
        && matches!(row.right.as_ref(), Some(c) if c.kind == CellKind::Equal)
}

/// 虚拟列表渲染双栏 diff；连续未变化行默认折叠，点击折叠行展开。
pub fn diff_view(ui: &mut Ui<'_>, rows: &[DiffRow], height: f32, expanded: &mut std::collections::HashSet<usize>) {
    let t = ui.theme();
    let lines = split_rows(rows);
    if lines.is_empty() {
        ui.text(crate::t!("app-diff-none")).muted().text_sm();
        return;
    }
    let mut view: Vec<ViewRow> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if is_unchanged(&lines[i]) {
            let start = i;
            while i < lines.len() && is_unchanged(&lines[i]) {
                i += 1;
            }
            if expanded.contains(&start) {
                view.push(ViewRow::Unfold {
                    start,
                    count: i - start,
                });
                for idx in start..i {
                    view.push(ViewRow::Line(idx));
                }
            } else {
                view.push(ViewRow::Fold {
                    start,
                    count: i - start,
                });
            }
        } else {
            view.push(ViewRow::Line(i));
            i += 1;
        }
    }
    let dark = t.is_dark();
    let card = t.surface;
    let (add_line, add_word, add_edge) = shades(card, t.success, dark);
    let (del_line, del_word, del_edge) = shades(card, t.danger, dark);
    let n = view.len();
    let mut toggle: Option<(usize, bool)> = None;
    ui.list(n)
        .estimated_row_height(22)
        .h(height)
        .bordered()
        .rounded_md()
        .show(|ui, i| match &view[i] {
            ViewRow::Fold { start, count } => {
                let ((), resp) = ui
                    .row()
                    .w_fill()
                    .min_h(22)
                    .px(8)
                    .gap(6)
                    .items_center()
                    .bg(t.muted)
                    .hover(|s| s.bg(t.border))
                    .children_with_response(|ui| {
                        ui.icon(cpui::IconName::ChevronRight)
                            .size(14)
                            .text_color(t.muted_foreground);
                        ui.text(crate::t!("app-diff-folded", count = *count))
                            .text_sm()
                            .muted();
                    });
                if resp.clicked() {
                    toggle = Some((*start, true));
                }
            }
            ViewRow::Unfold { start, count } => {
                let ((), resp) = ui
                    .row()
                    .w_fill()
                    .min_h(22)
                    .px(8)
                    .gap(6)
                    .items_center()
                    .bg(t.muted)
                    .hover(|s| s.bg(t.border))
                    .children_with_response(|ui| {
                        ui.icon(cpui::IconName::ChevronDown)
                            .size(14)
                            .text_color(t.muted_foreground);
                        ui.text(crate::t!("app-diff-folded", count = *count))
                            .text_sm()
                            .muted();
                    });
                if resp.clicked() {
                    toggle = Some((*start, false));
                }
            }
            ViewRow::Line(idx) => {
                let r = &lines[*idx];
                let left_active = matches!(r.left.as_ref(), Some(c) if c.kind == CellKind::Remove);
                let right_active = matches!(r.right.as_ref(), Some(c) if c.kind == CellKind::Add);
                let row = ui.row().w_fill().min_h(22).items_center();
                row.children(|ui| {
                    let left_row = ui
                        .row()
                        .w(cpui::Sizing::Grow(1.0))
                        .min_w(0.0)
                        .min_h(22)
                        .items_center()
                        .overflow_hidden();
                    let left_row = if left_active { left_row.bg(del_line) } else { left_row };
                    left_row.children(|ui| {
                        ui.column()
                            .w(3)
                            .self_stretch()
                            .bg(if left_active { del_edge } else { Color::hex(0).alpha(0.0) });
                        if let Some(c) = r.left.as_ref() {
                            let no = c.no.to_string();
                            ui.text(no)
                                .mono()
                                .text_sm()
                                .tabular_nums(true)
                                .text_color(t.muted_foreground)
                                .text_align(Align::End)
                                .w(28);
                            ui.text(if left_active { "-" } else { " " })
                                .mono()
                                .text_sm()
                                .font_bold()
                                .text_color(if left_active { t.danger } else { t.muted_foreground })
                                .text_align(Align::Center)
                                .w(16);
                            ui.rich_text::<()>(|rt| {
                                for seg in &c.segments {
                                    let run = rt.text(&seg.text).mono().text_color(t.foreground);
                                    if seg.highlight {
                                        drop(run.bg(del_word));
                                    } else {
                                        drop(run);
                                    }
                                }
                            })
                            .text_sm()
                            .selectable()
                            .w_fill();
                        }
                    });
                    ui.column().w(1).self_stretch().bg(t.border);
                    let right_row = ui
                        .row()
                        .w(cpui::Sizing::Grow(1.0))
                        .min_w(0.0)
                        .min_h(22)
                        .items_center()
                        .overflow_hidden();
                    let right_row = if right_active { right_row.bg(add_line) } else { right_row };
                    right_row.children(|ui| {
                        ui.column()
                            .w(3)
                            .self_stretch()
                            .bg(if right_active { add_edge } else { Color::hex(0).alpha(0.0) });
                        if let Some(c) = r.right.as_ref() {
                            let no = c.no.to_string();
                            ui.text(no)
                                .mono()
                                .text_sm()
                                .tabular_nums(true)
                                .text_color(t.muted_foreground)
                                .text_align(Align::End)
                                .w(28);
                            ui.text(if right_active { "+" } else { " " })
                                .mono()
                                .text_sm()
                                .font_bold()
                                .text_color(if right_active { t.success } else { t.muted_foreground })
                                .text_align(Align::Center)
                                .w(16);
                            ui.rich_text::<()>(|rt| {
                                for seg in &c.segments {
                                    let run = rt.text(&seg.text).mono().text_color(t.foreground);
                                    if seg.highlight {
                                        drop(run.bg(add_word));
                                    } else {
                                        drop(run);
                                    }
                                }
                            })
                            .text_sm()
                            .selectable()
                            .w_fill();
                        }
                    });
                });
            }
        });
    if let Some((start, open)) = toggle {
        if open {
            expanded.insert(start);
        } else {
            expanded.remove(&start);
        }
    }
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
    let row = ui.row().w_fill().min_h(22).items_center().rounded(t.radius_sm);
    let row = match bg {
        Some(bg) => row.bg(bg),
        None => row,
    };
    row.children(|ui| {
        ui.column().w(3).self_stretch().bg(edge);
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
    fn split_rows_align_modified_lines() {
        let d = diff_lines("a = 1\nb = 2", "a = 2\nb = 2");
        let rows = split_rows(&d.rows);
        assert_eq!(rows.len(), 2);
        let left = rows[0].left.as_ref().unwrap();
        let right = rows[0].right.as_ref().unwrap();
        assert_eq!((left.no, right.no), (1, 1));
        assert_eq!(left.kind, CellKind::Remove);
        assert_eq!(right.kind, CellKind::Add);
        assert!(left.segments.iter().any(|s| s.highlight && s.text.contains('1')));
        assert!(right.segments.iter().any(|s| s.highlight && s.text.contains('2')));
        let equal = &rows[1];
        assert_eq!(equal.left.as_ref().unwrap().kind, CellKind::Equal);
        assert_eq!(equal.right.as_ref().unwrap().kind, CellKind::Equal);
        assert_eq!(equal.right.as_ref().unwrap().no, 2);
    }
}
