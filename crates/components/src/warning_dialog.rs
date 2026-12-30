//! The dialog that warns before something that's hard to take back: what's about to happen, why
//! to think twice, and the answers.

use gpui::{App, ElementId, ScrollHandle, SharedString, Window, canvas, div, prelude::*};
use theme::{ActiveTheme, Dp, HAIRLINE, Typeset, dp};

use crate::{
    Button, ButtonStyle, Callback, FadeText, IconName, callback, child_id,
    dialog::dialog,
    fade_text::{Edge, paint_fade},
};

/// How tall the list gets before it scrolls.
const MOST_ROWS: f32 = 6.9;
/// In a window shorter than this, what the dialog says scrolls with the list, so both fit.
const SHORT: Dp = dp(290.);

/// Files a dialog asks about that are in one place.
pub struct DialogFiles {
    /// Named above them, unless it's the one the window shows.
    pub place: Option<SharedString>,
    /// Each one's name and the folder it's in.
    pub files: Vec<(SharedString, SharedString)>,
}

/// Comments a dialog asks about that are on one thing, such as a pull request.
pub struct DialogComments {
    pub on: SharedString,
    /// What the review they're in is called and what it says, when that isn't sent either.
    pub summary: Option<(SharedString, SharedString)>,
    /// The lines each is on, such as "hold.rs:8-10", and what it says.
    pub comments: Vec<(SharedString, SharedString)>,
}

/// What it's about when that's listed.
struct Listed {
    /// Over the list.
    label: SharedString,
    rows: Vec<Row>,
}

enum Row {
    Place(SharedString),
    File {
        name: SharedString,
        folder: SharedString,
    },
    Summary {
        name: SharedString,
        text: SharedString,
    },
    Comment {
        lines: SharedString,
        text: SharedString,
    },
}

#[derive(IntoElement)]
pub struct WarningDialog {
    id: ElementId,
    title: SharedString,
    subject: SharedString,
    listed: Option<Listed>,
    text: SharedString,
    confirm: SharedString,
    cancel_keys: Option<SharedString>,
    confirm_keys: Option<SharedString>,
    on_confirm: Option<Callback<()>>,
    on_cancel: Option<Callback<()>>,
    apart: Option<(&'static str, ButtonStyle, Callback<()>)>,
}

impl WarningDialog {
    /// Asks `title` about `subject`, which shows in the code font, and says why in `text`. Either
    /// can be empty. The button that goes ahead says `confirm`.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        subject: impl Into<SharedString>,
        text: impl Into<SharedString>,
        confirm: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subject: subject.into(),
            listed: None,
            text: text.into(),
            confirm: confirm.into(),
            cancel_keys: None,
            confirm_keys: None,
            on_confirm: None,
            on_cancel: None,
            apart: None,
        }
    }

    /// Lists what it's about when that's several files, in place of a subject. A long list scrolls.
    pub fn files(self, files: Vec<DialogFiles>) -> Self {
        let rows = files.into_iter().flat_map(|DialogFiles { place, files }| {
            let files = files.into_iter();
            let files = files.map(|(name, folder)| Row::File { name, folder });
            place.map(Row::Place).into_iter().chain(files)
        });
        self.list("Affected files:", rows.collect())
    }

    /// Lists the comments it's about under `label`, in place of a subject. A long list scrolls.
    pub fn comments(
        self,
        label: impl Into<SharedString>,
        comments: impl IntoIterator<Item = DialogComments>,
    ) -> Self {
        let rows = comments.into_iter().flat_map(
            |DialogComments {
                 on,
                 summary,
                 comments,
             }| {
                let summary = summary.map(|(name, text)| Row::Summary { name, text });
                let comments = comments.into_iter();
                let comments = comments.map(|(lines, text)| Row::Comment { lines, text });
                let place = std::iter::once(Row::Place(on));
                place.chain(summary).chain(comments)
            },
        );
        self.list(label, rows.collect())
    }

    fn list(mut self, label: impl Into<SharedString>, rows: Vec<Row>) -> Self {
        let label = label.into();
        self.listed = (!rows.is_empty()).then_some(Listed { label, rows });
        self
    }

    /// The keys that cancel, shown on Cancel.
    pub fn cancel_keys(mut self, keys: Option<SharedString>) -> Self {
        self.cancel_keys = keys;
        self
    }

    /// The keys that go ahead, shown on that button.
    pub fn confirm_keys(mut self, keys: Option<SharedString>) -> Self {
        self.confirm_keys = keys;
        self
    }

    pub fn on_confirm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_confirm = Some(callback(handler));
        self
    }

    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(callback(handler));
        self
    }

    /// A third answer, which loses work, such as Don't save. It sits apart at the left, in red.
    pub fn on_discard(
        mut self,
        label: &'static str,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.apart = Some((label, ButtonStyle::Danger, callback(handler)));
        self
    }

    /// A third answer that goes ahead another way and loses nothing. It sits apart at the left.
    pub fn on_other(
        mut self,
        label: &'static str,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.apart = Some((label, ButtonStyle::Secondary, callback(handler)));
        self
    }
}

impl RenderOnce for WarningDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll =
            window.use_keyed_state(child_id(&self.id, "scroll"), cx, |_, _| ScrollHandle::new());
        let scroll = scroll.read(cx).clone();
        let colors = &cx.theme().colors;
        let density = cx.density();
        let cancel = Button::new(child_id(&self.id, "cancel"), "Cancel");
        let cancel = match self.cancel_keys {
            Some(keys) => cancel.shortcut(keys),
            None => cancel,
        };
        let cancel = match self.on_cancel {
            Some(handler) => cancel.on_click(move |window, cx| handler((), window, cx)),
            None => cancel,
        };
        // Outlined, so going ahead is no louder than cancelling.
        let confirm =
            Button::new(child_id(&self.id, "confirm"), self.confirm).style(ButtonStyle::Outline);
        let confirm = confirm.when_some(self.confirm_keys, Button::shortcut);
        let confirm = match self.on_confirm {
            Some(handler) => confirm.on_click(move |window, cx| handler((), window, cx)),
            None => confirm,
        };
        let apart = self.apart.map(|(label, style, handler)| {
            Button::new(child_id(&self.id, "apart"), label)
                .style(style)
                .on_click(move |window, cx| handler((), window, cx))
        });
        let row_height = density.small.line_height + dp(6.);
        let row = || {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(row_height)
                .px_3()
        };
        let fonts = &cx.theme().fonts;
        let code = &fonts.code;
        let named = |name: SharedString, font: &SharedString, rest: SharedString| {
            row()
                .child(
                    div()
                        .flex_none()
                        .font_family(font.clone())
                        .text_color(colors.text)
                        .child(name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(colors.text_faint)
                        .child(FadeText::new(rest, |colors| colors.surface_app)),
                )
        };
        let text = (!self.text.is_empty()).then(|| {
            div()
                .flex_none()
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(self.text)
        });
        let short = window.viewport_size().height < SHORT.to_pixels(window.rem_size());
        let (text_in_list, text) = match short && self.listed.is_some() {
            true => (text, None),
            false => (None, text),
        };
        let fewest_rows = if text_in_list.is_some() { 1.5 } else { 2. };
        let list = self.listed.map(|Listed { label, rows }| {
            let rows = rows.into_iter().map(|listed| match listed {
                Row::Place(place) => row().text_color(colors.text_faint).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(FadeText::new(place, |colors| colors.surface_app)),
                ),
                Row::File { name, folder } => named(name, code, folder).font_family(code.clone()),
                Row::Summary { name, text } => named(name, &fonts.ui, text),
                Row::Comment { lines, text } => named(lines, code, text),
            });
            let background = colors.surface_app;
            let fade = {
                let scroll = scroll.clone();
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        // Less than a pixel is a rounding error.
                        if scroll.offset().y > HAIRLINE - scroll.max_offset().y {
                            paint_fade(bounds, Edge::Bottom, background, window);
                        }
                    },
                )
            };
            div()
                .flex()
                .flex_col()
                .min_h_0()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .typeset(density.small)
                        .text_color(colors.text_muted)
                        .child(label),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .min_h(row_height * fewest_rows)
                        .rounded(density.radius_md)
                        .border_1()
                        .border_color(colors.border_subtle)
                        .bg(background)
                        .overflow_hidden()
                        .child(
                            div()
                                .id(child_id(&self.id, "listed"))
                                .flex()
                                .flex_col()
                                .min_h_0()
                                .py_1()
                                .max_h(row_height * MOST_ROWS)
                                .overflow_y_scroll()
                                .track_scroll(&scroll)
                                .typeset(density.small)
                                .children(rows)
                                .children(text_in_list.map(|text| text.px_3().py_1())),
                        )
                        .child(fade.absolute().inset_0()),
                )
        });
        let warning = |colors: &theme::ThemeColors| colors.diff_modified;
        let icon = IconName::TriangleAlert;
        dialog(self.id, icon, warning, self.title, self.subject, cx)
            .children(list)
            .children(text)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(div().flex().flex_1().children(apart))
                    .child(cancel)
                    .child(
                        div()
                            .debug_selector(|| "confirm-warning".into())
                            .child(confirm),
                    ),
            )
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
