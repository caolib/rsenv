//! 搜索命中高亮。

use cpui::{Color, Element, FontWeight, RichText, TextRun, Ui};

use crate::app::logic::highlight_ranges;

fn styled(run: TextRun<'_>, hit: bool, hl: Color, mono: bool, weight: Option<FontWeight>) -> TextRun<'_> {
    let mut run = run;
    if hit {
        run = run.bg(hl);
    }
    if mono {
        run = run.mono();
    }
    if let Some(w) = weight {
        run = run.font_weight(w);
    }
    run
}

/// 把 `text` 渲染为富文本，命中 `query` 的片段带背景色。调用方可继续链式设置字号、截断等。
pub fn rich<'u, 'a>(
    ui: &'u mut Ui<'a>,
    text: &str,
    query: &str,
    mono: bool,
    weight: Option<FontWeight>,
) -> Element<'u, 'a, RichText<()>> {
    let ranges = highlight_ranges(text, query);
    let hl = ui.theme().warning.alpha(0.35);
    ui.rich_text::<()>(|t| {
        let mut last = 0;
        for r in ranges {
            if last < r.start {
                styled(t.text(&text[last..r.start]), false, hl, mono, weight);
            }
            styled(t.text(&text[r.start..r.end]), true, hl, mono, weight);
            last = r.end;
        }
        if last < text.len() {
            styled(t.text(&text[last..]), false, hl, mono, weight);
        }
    })
}
