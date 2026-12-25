//! The bar over a file's lines: what it's called, where it is, how much of it changed, and for
//! uncommitted work, how much of it is staged and the ways to stage it and edit it.

use components::{
    Button, ButtonStyle, DiffStat, FadeText, Icon, IconButton, IconName, RingFill, StatusRing,
    text_tooltip,
};
use gpui::{AnyElement, Context, ElementId, SharedString, Window, div, prelude::*};
use model::{FileStatus, Staging};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{ReadingEvent, ReadingView, StageFile, lines::Body, measure::header_height};
use crate::{file_icon::file_icon, shortcut::shortcut, view_callback};

impl ReadingView {
    /// Whether staging `file` is up to this page. One with conflicts is staged by resolving them.
    fn can_stage(&self, file: usize) -> bool {
        self.subject.is_uncommitted() && !self.files[file].file.change.is_conflicted()
    }

    /// Asks for the file being read to be staged, or unstaged once all of it is.
    pub(super) fn stage_file(&mut self, _: &StageFile, _: &mut Window, cx: &mut Context<Self>) {
        let file = self.current_file();
        if file < self.files.len() && self.can_stage(file) {
            self.ask_to_stage(file, cx);
        } else {
            cx.propagate();
        }
    }

    /// Whether `file`'s title has its buttons: while it's being read or the pointer is on it.
    fn is_near(&self, file: usize) -> bool {
        file == self.current_file() || self.hovered_title == Some(file)
    }

    /// Whether `file`'s title has a Stage button.
    fn offers_stage(&self, file: usize) -> bool {
        let staging = self.files[file].file.change.staging();
        self.can_stage(file) && self.is_near(file) && staging != Staging::Staged
    }

    fn ask_to_stage(&self, file: usize, cx: &mut Context<Self>) {
        let path = self.files[file].file.change.path.clone();
        cx.emit(ReadingEvent::ToggleStaged(path));
    }

    /// The title of `file`. The one that stays over the page is `sticky`.
    pub(super) fn file_title(
        &self,
        file: usize,
        sticky: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let narrow = self.is_narrow(window);
        let tight = self.is_tight(window) && self.offers_stage(file);
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let page_file = &self.files[file];
        let change = &page_file.file.change;
        let place = match &change.renamed_from {
            Some(from) => format!("from {}", from.display()).into(),
            None => change.folder(),
        };
        let name = change.name();
        let (added, removed) = match &page_file.body {
            Body::Note(why) if !why.blocks() => (0, 0),
            _ => (change.added, change.removed),
        };
        let deleted = change.status() == FileStatus::Deleted;
        let color = match change.is_conflicted() {
            true => colors.diff_removed,
            false => colors.text_strong,
        };
        div()
            .id(ElementId::NamedInteger(
                match sticky {
                    true => "sticky-title",
                    false => "title",
                }
                .into(),
                file as u64,
            ))
            .debug_selector(|| format!("reading-file:{name}"))
            .flex()
            .items_center()
            .gap_2()
            .h(header_height(density))
            .px(density.row_padding)
            .bg(colors.surface_raised)
            .border_y_1()
            .border_color(colors.border)
            .font_family(theme.fonts.ui.clone())
            .typeset(density.body)
            .whitespace_nowrap()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered || this.hovered_title == Some(file) {
                    this.hovered_title = hovered.then_some(file);
                    cx.notify();
                }
            }))
            .child(file_icon(&change.path, &self.projects, cx))
            .child(
                div()
                    .min_w_0()
                    .text_color(color)
                    .when(deleted, |name| name.line_through())
                    .child(FadeText::new(name.clone(), |colors| colors.surface_raised)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(colors.text_muted)
                    .children(
                        (!narrow).then(|| FadeText::new(place, |colors| colors.surface_raised)),
                    ),
            )
            .children(
                self.can_stage(file)
                    .then(|| self.file_actions(file, narrow, tight, cx)),
            )
            .children((!tight).then(|| DiffStat::new(added, removed)))
            .into_any_element()
    }

    /// How much of `file` is staged, unless it's `tight`, then its buttons.
    fn file_actions(
        &self,
        file: usize,
        narrow: bool,
        tight: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let change = &self.files[file].file.change;
        let editable =
            change.status() != FileStatus::Deleted && self.files[file].file.document.is_some();
        let path = change.path.clone();
        let edit = (self.is_near(file) && editable).then(|| {
            IconButton::new(("edit", file), IconName::Pencil)
                .on_raised()
                .tooltip("Edit file")
                .on_click(view_callback(cx, move |_: &mut Self, _, cx| {
                    cx.emit(ReadingEvent::Open(path.clone()))
                }))
        });
        let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.ask_to_stage(file, cx)
        };
        let staged = match change.staging() {
            Staging::Staged => Some("Staged"),
            Staging::Partly => Some("Partly staged"),
            Staging::Unstaged => None,
        };
        let whole = change.staging() == Staging::Staged;
        let held = change.merged_in.filter(|_| change.is_held());
        let unstage = view_callback(cx, toggle);
        let staged = staged.filter(|_| !tight).map(|label| {
            let colors = &cx.theme().colors;
            div()
                .id(("staged", file))
                .flex()
                .items_center()
                .gap(dp(6.))
                .typeset(cx.density().small)
                .text_color(colors.text_faint)
                .child(match whole {
                    true => Icon::new(IconName::Check)
                        .size(IconSize::Small)
                        .color(colors.text_faint)
                        .into_any_element(),
                    // As the Changes panel marks it.
                    false => StatusRing::new(("partly", file), RingFill::Half)
                        .color(|colors| colors.text_faint)
                        .into_any_element(),
                })
                .children((!narrow).then(|| SharedString::from(label)))
                .when_some(held, |staged, joining| {
                    staged.tooltip(text_tooltip(crate::project::part_of(joining)))
                })
                .when(whole && held.is_none(), |staged| {
                    staged
                        .cursor_pointer()
                        .tooltip(text_tooltip("Unstage".into()))
                        .hover(|staged| staged.text_color(colors.text_strong))
                        .on_click(move |_, window, cx| unstage(window, cx))
                })
        });
        let stage = self.offers_stage(file).then(|| {
            let keys = shortcut(&StageFile, cx).filter(|_| !narrow);
            Button::new(("stage", file), "Stage")
                .style(ButtonStyle::Quiet)
                .small()
                .when_some(keys, Button::shortcut)
                .on_click(view_callback(cx, toggle))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .children(edit)
            .children(staged)
            .children(stage)
            .into_any_element()
    }
}
