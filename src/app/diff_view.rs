//! 差异视图：JSON 统一 diff 与 Path 变量逐项 diff。

use cpui::Ui;

use crate::core::backup::PathVarDiff;
use crate::core::diff::{DiffRow, PathStatus, RowKind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Equal,
    Add,
    Remove,
    Fold,
}

pub struct ULine {
    pub kind: LineKind,
    pub text: String,
}

/// 把分栏 DiffRow 转为统一视图的显示行（Modify 拆成 -/+ 两行）。
pub fn unified_rows(rows: &[DiffRow]) -> Vec<ULine> {
    let mut out = Vec::new();
    for r in rows {
        match r.kind {
            RowKind::Equal => {
                if let Some((_, s)) = &r.right {
                    out.push(ULine {
                        kind: LineKind::Equal,
                        text: s.clone(),
                    });
                }
            }
            RowKind::Add => {
                if let Some((_, s)) = &r.right {
                    out.push(ULine {
                        kind: LineKind::Add,
                        text: s.clone(),
                    });
                }
            }
            RowKind::Remove => {
                if let Some((_, s)) = &r.left {
                    out.push(ULine {
                        kind: LineKind::Remove,
                        text: s.clone(),
                    });
                }
            }
            RowKind::Modify => {
                if let Some((_, s)) = &r.left {
                    out.push(ULine {
                        kind: LineKind::Remove,
                        text: s.clone(),
                    });
                }
                if let Some((_, s)) = &r.right {
                    out.push(ULine {
                        kind: LineKind::Add,
                        text: s.clone(),
                    });
                }
            }
            RowKind::Fold => out.push(ULine {
                kind: LineKind::Fold,
                text: format!("⋯ {} 行未变化", r.folded),
            }),
        }
    }
    out
}

/// 虚拟列表渲染统一 diff。
pub fn diff_view(ui: &mut Ui<'_>, rows: &[DiffRow], height: f32) {
    let t = ui.theme();
    let lines = unified_rows(rows);
    if lines.is_empty() {
        ui.text("无差异").muted().text_sm();
        return;
    }
    let n = lines.len();
    ui.list(n)
        .row_height(20)
        .h(height)
        .bordered()
        .rounded_md()
        .show(|ui, i| {
            let l = &lines[i];
            let (prefix, color, bg) = match l.kind {
                LineKind::Equal => (" ", t.foreground, None),
                LineKind::Add => ("+", t.success, Some(t.success.alpha(0.12))),
                LineKind::Remove => ("-", t.danger, Some(t.danger.alpha(0.12))),
                LineKind::Fold => ("⋯", t.muted_foreground, Some(t.muted)),
            };
            let row = ui.row().w_fill().h_fill().px(8).gap(6).items_center();
            let row = match bg {
                Some(b) => row.bg(b),
                None => row,
            };
            row.children(|ui| {
                ui.text(prefix).mono().text_sm().text_color(color);
                if l.kind == LineKind::Fold {
                    ui.text(&l.text).text_sm().muted();
                } else {
                    ui.text(&l.text)
                        .mono()
                        .text_sm()
                        .text_color(color)
                        .truncate()
                        .w_fill();
                }
            });
        });
}

/// Path 类变量的逐项差异。
pub fn path_diff_view(ui: &mut Ui<'_>, diffs: &[PathVarDiff], height: f32) {
    let t = ui.theme();
    if diffs.is_empty() {
        ui.text("Path 变量无变化").text_sm().muted();
        return;
    }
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
                        for r in &d.rows {
                            let (prefix, color) = match r.status {
                                PathStatus::Added => ("+", t.success),
                                PathStatus::Removed => ("-", t.danger),
                                PathStatus::Unchanged => (" ", t.muted_foreground),
                            };
                            ui.row().w_fill().gap(6).children(|ui| {
                                ui.text(prefix).mono().text_color(color).font_bold();
                                ui.text(&r.path)
                                    .mono()
                                    .text_sm()
                                    .selectable()
                                    .w_fill()
                                    .text_color(color);
                            });
                        }
                    });
                }
            });
        });
}
