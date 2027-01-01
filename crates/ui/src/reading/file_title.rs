//! The bar over a file's lines, with the ways to stage and edit it.

use components::{
    Button, ButtonStyle, DiffStat, DrawnApart as _, FadeText, Icon, IconButton, IconName, RingFill,
    StatusRing, text_tooltip,
};
use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*};
use model::{FileStatus, Staging};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{ReadingEvent, ReadingView, StageFile, file_id, lines::Body, measure::header_height};
use crate::{file_icon::file_icon, shortcut::shortcut, view_callback};

impl ReadingView {
    /// A file with conflicts is staged by resolving them, not from this page.
    fn can_stage(&self, file: usize) -> bool {
        self.subject.is_uncommitted() && !self.files[file].file.change.is_conflicted()
    }

    /// Asks for the file to be unstaged once all of it is staged.
    pub(super) fn stage_file(&mut self, _: &StageFile, _: &mut Window, cx: &mut Context<Self>) {
        let file = self.current_file().filter(|&file| file < self.files.len());
        match file.filter(|&file| self.can_stage(file)) {
            Some(file) => self.ask_to_stage(file, cx),
            None => cx.propagate(),
        }
    }

    /// A title has its buttons while its file is being read or the pointer is on it.
    fn is_near(&self, file: usize) -> bool {
        self.current_file() == Some(file)
            || self.hovered_title.as_ref() == Some(&self.files[file].file.change.path)
    }

    fn offers_stage(&self, file: usize) -> bool {
        let staging = self.files[file].file.change.staging();
        self.can_stage(file) && self.is_near(file) && staging != Staging::Staged
    }

    fn ask_to_stage(&self, file: usize, cx: &mut Context<Self>) {
        let path = self.files[file].file.change.path.clone();
        cx.emit(ReadingEvent::ToggleStaged(path));
    }

    /// `sticky` for the title that stays over the page.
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
        let path = change.path.clone();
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
            .id((
                file_id(&path),
                match sticky {
                    true => "sticky-title",
                    false => "title",
                },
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
                if *hovered || this.hovered_title.as_ref() == Some(&path) {
                    this.hovered_title = hovered.then(|| path.clone());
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

    /// Says how much of the file is staged, unless it's `tight`.
    fn file_actions(
        &self,
        file: usize,
        narrow: bool,
        tight: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let change = &self.files[file].file.change;
        // A pull request's branch can be any, not the one that's checked out.
        let editable = !self.is_pull_request()
            && change.status() != FileStatus::Deleted
            && self.files[file].file.document.is_some();
        let path = change.path.clone();
        let edit = (self.is_near(file) && editable).then(|| {
            IconButton::new("edit", IconName::Pencil)
                .on_raised()
                .tooltip("Edit file")
                .on_click(view_callback(cx, move |_: &mut Self, _, cx| {
                    cx.emit(ReadingEvent::Open(path.clone()))
                }))
        });
        let layout = self.layout;
        let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            if this.layout == layout {
                this.ask_to_stage(file, cx)
            }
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
                .id("staged")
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
                    false => StatusRing::new("partly", RingFill::Half)
                        .size(dp(10.))
                        .color(|colors| colors.text_faint)
                        .into_any_element(),
                })
                .children((!narrow).then(|| SharedString::from(label)))
                .when_some(held, |staged, joining| {
                    staged.with_tooltip(text_tooltip(crate::project::part_of(joining)))
                })
                .when(whole && held.is_none(), |staged| {
                    staged
                        .cursor_pointer()
                        .with_tooltip(text_tooltip("Unstage".into()))
                        .hover(|staged| staged.text_color(colors.text_strong))
                        .on_click(move |_, window, cx| unstage(window, cx))
                })
        });
        let stage = self.offers_stage(file).then(|| {
            let keys = shortcut(&StageFile, cx).filter(|_| !narrow);
            Button::new("stage", "Stage")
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
