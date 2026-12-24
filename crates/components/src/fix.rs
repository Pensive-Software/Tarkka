//! One way to fix a problem: what to do, then the commands to run or addresses to open, each on
//! its own line and broken only between words.

use gpui::{App, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Typeset};

#[derive(IntoElement)]
pub struct Fix {
    how: SharedString,
    lines: Vec<SharedString>,
}

impl Fix {
    pub fn new(
        how: impl Into<SharedString>,
        lines: impl IntoIterator<Item = impl Into<SharedString>>,
    ) -> Self {
        Self {
            how: how.into(),
            lines: lines.into_iter().map(Into::into).collect(),
        }
    }
}

impl RenderOnce for Fix {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        // GPUI also wraps at a slash, which splits addresses, so each word is its own element.
        let lines = self.lines.into_iter().map(|line| {
            let words: Vec<_> = (line.split_inclusive(' '))
                .map(|word| {
                    div()
                        .max_w_full()
                        .debug_selector(|| format!("fix:{}", word.trim_end()))
                        .child(word.to_owned())
                })
                .collect();
            div()
                .flex()
                .flex_wrap()
                .text_color(theme.colors.text)
                .children(words)
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .mt_1()
            .font_family(theme.fonts.code.clone())
            .typeset(cx.density().small)
            .text_color(theme.colors.text_muted)
            .child(self.how)
            .children(lines)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

#[cfg(test)]
mod tests;
