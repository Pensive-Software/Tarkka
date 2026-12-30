//! Folds the list of files behind a button where the page would be too narrow beside it. Opened
//! there, the list goes over the page.

use components::{IconButton, IconName};
use gpui::{AnyElement, Context, Focusable, Window, div, prelude::*};
use theme::{ActiveTheme, Shadow};

use super::{ReadingView, measure::TIGHT, noted_bounds};
use crate::{PANEL, view_callback};

impl ReadingView {
    /// Goes by the window until the view has been painted.
    pub(super) fn folds_list(&self, window: &Window) -> bool {
        let room = self.list.room.get();
        let room = room.map_or(window.viewport_size().width, |room| room.size.width);
        !self.listed_beside && room < (PANEL + TIGHT).to_pixels(window.rem_size())
    }

    /// Call it before drawing. A search keeps the list open, whether its key was just pressed or
    /// the window got smaller around it.
    pub(super) fn fold_list(&mut self, window: &Window, cx: &Context<Self>) {
        let searches = self.is_finding(cx) || self.find.focus_handle(cx).is_focused(window);
        self.list.open = self.folds_list(window) && (self.list.open || searches);
    }

    /// Ends a search too, which would keep the list open.
    pub(super) fn close_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list.open = false;
        if self.is_finding(cx) {
            self.stop_finding(cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// For what else opens over the page.
    pub(super) fn close_list_over_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.open {
            self.close_list(window, cx);
        }
    }

    pub(super) fn toggle_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.open {
            return self.close_list(window, cx);
        }
        self.list.open = true;
        self.keys_open = false;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn list_button(&self, window: &Window, cx: &Context<Self>) -> Option<IconButton> {
        let tooltip = match self.list.open {
            true => "Hide files",
            false => "Show files",
        };
        self.folds_list(window).then(|| {
            IconButton::new("files-button", IconName::PanelLeft)
                .tooltip(tooltip)
                .when(self.list.open, |button| button.color(|colors| colors.text))
                .on_click(view_callback(cx, Self::toggle_list))
        })
    }

    /// The page, and the list unless it's folded away or what the view is in has one.
    pub(super) fn files_and_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.page(window, cx);
        let folds = self.folds_list(window);
        let shows = !self.listed_beside && (!folds || self.list.open);
        let list = shows.then(|| self.files_panel(window, cx));
        let colors = &cx.theme().colors;
        let list = list.map(|list| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(PANEL)
                .bg(colors.surface_panel)
                .border_r_1()
                .border_color(colors.border_subtle)
                .child(list)
        });
        let files = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .child(noted_bounds(&self.list.room));
        let files = match list {
            Some(list) if folds => {
                let beside = div()
                    .id("beside-files")
                    .debug_selector(|| "beside-files".into())
                    .flex_1()
                    // The page still scrolls there, and the list follows it.
                    .block_mouse_except_scroll()
                    .on_click(cx.listener(|this, _, window, cx| this.close_list(window, cx)));
                let list = list.occlude().shadow(Shadow::Medium.layers(cx));
                let over = div()
                    .absolute()
                    .inset_0()
                    .flex()
                    // Keeps the shadow off the title row and the rail.
                    .overflow_hidden()
                    .child(list)
                    .child(beside);
                files.child(page).child(over)
            }
            list => files.children(list).child(page),
        };
        match self.is_pull_request() {
            // The overview was already there while they were read.
            true => files.into_any_element(),
            false => self.arriving(files, "files-arriving"),
        }
    }
}

#[cfg(test)]
mod tests;
