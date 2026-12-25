//! Page Up, Page Down, Home and End, which scroll the page, or the list of comments while it's
//! open over it.

use gpui::{Context, Pixels, Window};
use theme::WindowTheme;

use super::{
    GoToEnd, GoToTop, PageDown, PageUp, ReadingView, measure::header_height, moving::GLIDE,
};

#[derive(Clone, Copy)]
enum To {
    Before,
    After,
    Top,
    End,
}

impl To {
    /// Where it goes from `scroll`, by `page` at a time, where `end` shows the last line.
    fn from(self, scroll: Pixels, page: Pixels, end: Pixels) -> Pixels {
        let end = end.max(Pixels::ZERO);
        match self {
            To::Before => (scroll - page).max(Pixels::ZERO),
            // The wheel can go past the end, and this doesn't go back from there.
            To::After => (scroll + page).min(end.max(scroll)),
            To::Top => Pixels::ZERO,
            To::End => end,
        }
    }
}

impl ReadingView {
    pub(super) fn page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.page_to(To::Before, window, cx);
    }

    pub(super) fn page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.page_to(To::After, window, cx);
    }

    pub(super) fn go_to_top(&mut self, _: &GoToTop, window: &mut Window, cx: &mut Context<Self>) {
        self.page_to(To::Top, window, cx);
    }

    pub(super) fn go_to_end(&mut self, _: &GoToEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.page_to(To::End, window, cx);
    }

    fn page_to(&mut self, to: To, window: &Window, cx: &mut Context<Self>) {
        let density = window.density(cx);
        // A line already read stays in view, unless there's only room for the next one.
        let line = density.code.line_height.to_pixels(window.rem_size());
        if self.comment_list.is_open() {
            let scroll = self.comment_list.shown_scroll();
            // The title that stays at the top covers some of it.
            let title = header_height(density).to_pixels(window.rem_size());
            let rows = scroll.handle().bounds().size.height - title;
            let page = (rows - line).max(line);
            let end = scroll.handle().max_offset().y;
            let to = -to.from(-scroll.headed(), page, end);
            match cx.reduce_motion() {
                true => scroll.jump_to(to),
                false => scroll.glide_to(to, GLIDE, window, cx),
            }
            return cx.notify();
        }
        if !self.is_measured(window, cx) {
            return;
        }
        let Some(band) = self.band_ahead(window, cx) else {
            return;
        };
        let end = self.geometry.height() - (band.bottom - band.scroll);
        let page = (band.height() - line).max(line);
        self.glide(to.from(band.scroll, page, end), window, cx);
        // The change being read is the one it scrolls to, as with the wheel.
        self.pinned = false;
        cx.notify();
    }
}
