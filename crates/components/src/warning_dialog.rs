//! The dialog that warns before something that's hard to take back: what's about to happen, why
//! to think twice, and the answers.

use gpui::{App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Typeset};

use crate::{Button, ButtonStyle, Callback, IconName, callback, child_id, dialog::dialog};

#[derive(IntoElement)]
pub struct WarningDialog {
    id: ElementId,
    title: SharedString,
    subject: SharedString,
    text: SharedString,
    confirm: SharedString,
    cancel_keys: Option<SharedString>,
    on_confirm: Option<Callback<()>>,
    on_cancel: Option<Callback<()>>,
    apart: Option<(&'static str, ButtonStyle, Callback<()>)>,
}

impl WarningDialog {
    /// Asks `title` about `subject`, which shows in the code font, and says why in `text`. The
    /// button that goes ahead says `confirm`.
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
            text: text.into(),
            confirm: confirm.into(),
            cancel_keys: None,
            on_confirm: None,
            on_cancel: None,
            apart: None,
        }
    }

    /// The keys that cancel, shown on Cancel.
    pub fn cancel_keys(mut self, keys: Option<SharedString>) -> Self {
        self.cancel_keys = keys;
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
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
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
        let confirm = match self.on_confirm {
            Some(handler) => confirm.on_click(move |window, cx| handler((), window, cx)),
            None => confirm,
        };
        let apart = self.apart.map(|(label, style, handler)| {
            Button::new(child_id(&self.id, "apart"), label)
                .style(style)
                .on_click(move |window, cx| handler((), window, cx))
        });
        let warning = |colors: &theme::ThemeColors| colors.diff_modified;
        let icon = IconName::TriangleAlert;
        dialog(self.id, icon, warning, self.title, self.subject, cx)
            .child(
                div()
                    .typeset(density.small)
                    .text_color(colors.text_muted)
                    .child(self.text),
            )
            .child(
                div()
                    .flex()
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
