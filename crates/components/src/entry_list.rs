//! A list setting's entries, one to a line, each with a button that removes it, and the field a new
//! one is typed into while the user adds some.

use gpui::{AnyElement, App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, HAIRLINE, Typeset, dp};

use crate::{Callback, FadeText, IconButton, IconName, RunField};

/// How tall an entry's line is.
const LINE_HEIGHT: f32 = 28.;

#[derive(IntoElement)]
pub struct EntryList {
    id: ElementId,
    entries: Vec<SharedString>,
    on_remove: Option<Callback<usize>>,
    field: Option<(RunField, AnyElement)>,
}

impl EntryList {
    pub fn new(id: impl Into<ElementId>, entries: Vec<SharedString>) -> Self {
        Self {
            id: id.into(),
            entries,
            on_remove: None,
            field: None,
        }
    }

    /// Called with the index of the entry whose button was pressed.
    pub fn on_remove(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_remove = Some(std::rc::Rc::new(handler));
        self
    }

    /// Ends the list with `field`, for a new entry, and `below` under it, such as how to add it.
    pub fn field(mut self, field: RunField, below: impl IntoElement) -> Self {
        self.field = Some((field, below.into_any_element()));
        self
    }
}

impl RenderOnce for EntryList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let on_remove = self.on_remove;
        let entries = self.entries.into_iter().enumerate().map(|(index, entry)| {
            let remove = on_remove.clone().map(|on_remove| {
                let button = IconButton::new("remove", IconName::X)
                    .size(dp(20.))
                    .on_raised()
                    .tooltip("Remove")
                    .on_click(move |window, cx| on_remove(index, window, cx));
                div()
                    .debug_selector(move || format!("remove-{index}"))
                    .child(button)
            });
            div()
                .id(index)
                .flex()
                .items_center()
                .gap_2()
                .h(dp(LINE_HEIGHT))
                .pl_2()
                .pr_1()
                .when(index > 0, |line| {
                    line.border_t(HAIRLINE).border_color(colors.border_subtle)
                })
                .font_family(cx.theme().fonts.code.clone())
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(div().flex_1().min_w_0().child(
                    FadeText::new(entry, |colors| colors.surface_panel).whole_in_tooltip("whole"),
                ))
                .children(remove)
        });
        let has_entries = entries.len() > 0;
        let entries = has_entries.then(|| {
            div()
                .rounded(density.radius_md)
                .border_1()
                .border_color(colors.border_subtle)
                .children(entries)
        });
        let field = self.field.map(|(field, below)| {
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(field.element(cx))
                .child(
                    div()
                        .pl_2()
                        .typeset(density.small)
                        .text_color(colors.text_faint)
                        .child(below),
                )
        });
        div()
            .id(self.id)
            .flex()
            .flex_col()
            .gap_1p5()
            .children(entries)
            .children(field)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
