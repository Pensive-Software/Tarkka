//! A block of code in markdown, and a change someone suggests to the lines they're commenting on.

use std::{ops::Range, time::Duration};

use gpui::{
    AnyElement, App, ClipboardItem, ElementId, HighlightStyle, SharedString, StyledText, Window,
    div, prelude::*,
};
use theme::{ActiveTheme, SyntaxRole, ThemeColors, Typeset, dp};

use super::Drawing;
use crate::{DiffRow, IconButton, IconName, LineKind, Tone, child_id, scroll_box::ScrollBox};

/// How long a copy button says it copied.
const COPIED: Duration = Duration::from_millis(1500);

/// The parts of some code that have a color, in order and apart.
pub type Colored = Vec<(Range<usize>, SyntaxRole)>;

/// What a block of code looks like beyond its text.
#[derive(Clone, Default)]
pub struct CodeLook {
    pub colors: Colored,
    /// The lines a suggestion removes and adds, in place of its text.
    pub lines: Vec<SuggestedLine>,
}

/// One line of a suggested change.
#[derive(Clone)]
pub struct SuggestedLine {
    pub kind: LineKind,
    pub number: Option<usize>,
    pub text: SharedString,
    pub colors: Colored,
    /// The words that differ from the line it replaces, or that replaces it.
    pub changed: Vec<Range<usize>>,
}

impl Drawing<'_> {
    pub(super) fn code(&self, index: usize, id: ElementId, cx: &App) -> AnyElement {
        let code = &self.look.document.code[index];
        let look = self.look.look.get(index).cloned().unwrap_or_default();
        let base = div()
            .font_family(cx.theme().fonts.code.clone())
            .typeset(self.density.code);
        if code.is_suggestion() {
            let lines = match look.lines.is_empty() {
                true => added(&code.text),
                false => look.lines,
            };
            let lines = lines.into_iter().map(|line| self.suggested(line));
            let lines: Vec<_> = lines.collect();
            let title = div()
                .flex()
                .items_center()
                .h(self.density.row_height)
                .px_3()
                .border_b_1()
                .border_color(self.colors.border)
                .typeset(self.density.small)
                .text_color(self.colors.text_muted)
                .child("Suggested change");
            return ScrollBox::new(
                id,
                base.flex().flex_col().whitespace_nowrap().children(lines),
            )
            .background(|colors| colors.surface_app)
            .title(title)
            .hovered(self.look.pointed)
            .into_any_element();
        }
        let text = SharedString::from(code.text.clone());
        let styled = StyledText::new(text.clone()).with_highlights(highlights(
            &look.colors,
            &[],
            None,
            &self.colors,
        ));
        if self.look.small {
            return base
                .text_color(self.colors.text_strong)
                .child(styled)
                .into_any_element();
        }
        let copy = CopyButton {
            id: child_id(&id, "copy"),
            text,
        };
        ScrollBox::new(id, base.px_3().py(dp(7.)).whitespace_nowrap().child(styled))
            .corner(copy)
            .hovered(self.look.pointed)
            .into_any_element()
    }

    fn suggested(&self, line: SuggestedLine) -> DiffRow {
        let fill = line.kind.word_fill(&self.colors);
        let highlights = highlights(&line.colors, &line.changed, fill, &self.colors);
        let text = StyledText::new(line.text).with_highlights(highlights);
        let content = div().pr_3().child(text);
        DiffRow::new(line.kind, line.number, content).narrow(true)
    }
}

/// The lines of a suggestion when what they'd replace isn't known.
fn added(text: &str) -> Vec<SuggestedLine> {
    let lines = text.lines().map(|line| SuggestedLine {
        kind: LineKind::Added,
        number: None,
        text: line.to_string().into(),
        colors: Colored::new(),
        changed: Vec::new(),
    });
    lines.collect()
}

/// The colors of some code, with `fill` behind the `changed` parts of it.
fn highlights(
    colors: &Colored,
    changed: &[Range<usize>],
    fill: Option<gpui::Hsla>,
    theme: &ThemeColors,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let colors = colors.iter().map(|(range, role)| {
        let color = Some(role(&theme.syntax));
        (
            range.clone(),
            HighlightStyle {
                color,
                ..Default::default()
            },
        )
    });
    let fills = changed.iter().map(|range| {
        let style = HighlightStyle {
            background_color: fill,
            ..Default::default()
        };
        (range.clone(), style)
    });
    gpui::combine_highlights(colors, fills).collect()
}

/// Copies some text, and says so for a moment.
#[derive(IntoElement)]
struct CopyButton {
    id: ElementId,
    text: SharedString,
}

impl RenderOnce for CopyButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let copied = window.use_keyed_state(child_id(&self.id, "copied"), cx, |_, _| None);
        let done = copied.read(cx).is_some();
        let theme = cx.theme();
        div()
            .rounded(cx.density().radius_md)
            .border_1()
            .border_color(theme.colors.control_outline)
            .bg(theme.colors.surface_raised)
            .child(
                IconButton::new(self.id, IconName::Copy)
                    .size(dp(22.))
                    .hover_fill(|colors| colors.surface_selected)
                    .outcome(if done { Tone::Success } else { Tone::Neutral })
                    .tooltip(if done { "Copied" } else { "Copy" })
                    .on_click(move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(self.text.to_string()));
                        copied.update(cx, |copied, cx| {
                            // Replacing the last one keeps its end from cutting this one short.
                            *copied = Some(cx.spawn(async move |copied, cx| {
                                cx.background_executor().timer(COPIED).await;
                                copied
                                    .update(cx, |copied, cx| {
                                        *copied = None;
                                        cx.notify();
                                    })
                                    .ok();
                            }));
                            cx.notify();
                        });
                    }),
            )
    }
}
