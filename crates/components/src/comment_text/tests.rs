use gpui::{Context, TestAppContext};
use theme::{DensityPreset, Theme};

use super::*;

/// How many lines are hidden of what someone said, going by what it was drawn as.
struct Measured {
    markdown: String,
    hidden: Option<f32>,
}

impl Render for Measured {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let said = Said::new("ana", Rc::new(Document::comment(&self.markdown)));
        let width = dp(400.).to_pixels(window.rem_size());
        let said = SaidInFull::new("said".into(), said, width, (dp(0.), dp(0.)));
        let text = said.text(width);
        let height = height_at(width, text, window, cx);
        self.hidden = said.hidden_lines(width, height, window, cx);
        div()
    }
}

#[gpui::test]
fn only_lines_of_text_count_towards_folding(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Theme::tarkka_dark());
        cx.set_global(DensityPreset::Calm.density());
    });
    let long = vec!["A line."; 24].join("\n");
    let image = "<img width=\"300\" height=\"400\" src=\"https://a.example/1.png\">";
    let closed = format!("<details><summary>Before</summary>\n\n{image}\n\n</details>");
    let images = format!("{image}\n\n").repeat(12);
    for (markdown, hidden) in [
        (long.clone(), Some(12.)),
        (format!("{image}\n\n{long}"), Some(12.)),
        (format!("{image} {long}"), Some(12.)),
        // The section's title is a line too.
        (format!("{long}\n\n{closed}"), Some(13.)),
        (format!("A line.\n\n{images}"), None),
    ] {
        let (view, cx) = cx.add_window_view(|_, _| Measured {
            markdown: markdown.clone(),
            hidden: None,
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.hidden),
            hidden,
            "{markdown}"
        );
    }
}
