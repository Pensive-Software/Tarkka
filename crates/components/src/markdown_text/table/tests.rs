use std::rc::Rc;

use gpui::{Context, TestAppContext};
use markdown::Document;
use theme::{DensityPreset, Theme};

use super::*;
use crate::{MarkdownText, height_at};

/// How tall what `markdown` makes is.
struct Measured {
    markdown: &'static str,
    height: Pixels,
}

impl Render for Measured {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = dp(400.).to_pixels(window.rem_size());
        let document = Rc::new(Document::comment(self.markdown));
        let text = MarkdownText::new("table", document, width);
        self.height = height_at(width, text, window, cx);
        div()
    }
}

#[gpui::test]
fn an_empty_row_is_as_tall_as_one_of_words(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Theme::tarkka_dark());
        cx.set_global(DensityPreset::Calm.density());
    });
    let mut height = |markdown| {
        let (view, cx) = cx.add_window_view(|_, _| Measured {
            markdown,
            height: Pixels::ZERO,
        });
        view.read_with(cx, |view, _| view.height)
    };
    let words = height("| a | b |\n|---|---|\n| c | d |");
    assert_eq!(height("| a | b |\n|---|---|\n| | |"), words);
}
