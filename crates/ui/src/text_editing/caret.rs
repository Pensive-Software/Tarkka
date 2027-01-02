//! Glides the text cursor to where it moved. Only what's drawn lags: typing, clicks and the input
//! method all go by where the cursor is.

use std::time::Duration;

use components::each_frame;
use gpui::{App, Pixels, Point, Window};
use settings::{Control, Setting};
use web_time::Instant;

/// Short enough that the cursor keeps up with a held key.
const GLIDE: Duration = Duration::from_millis(50);

pub(crate) static SMOOTH_CURSOR: Setting<bool> = Setting {
    key: "editor.smooth_cursor",
    name: "Smooth cursor",
    description: "The text cursor glides to where it moves instead of jumping there",
    default: true,
    control: Control::Toggle,
};

/// Where a view draws its cursor.
#[derive(Default)]
pub(crate) struct Caret(Option<Glide>);

struct Glide {
    /// The cursor's offset in the text, to tell the cursor moving from the text moving under it.
    offset: usize,
    from: Point<Pixels>,
    to: Point<Pixels>,
    start: Instant,
}

impl Glide {
    /// `None` once it's there.
    fn at(&self, now: Instant) -> Option<Point<Pixels>> {
        let elapsed = now.duration_since(self.start).as_secs_f32();
        let progress = elapsed / GLIDE.as_secs_f32();
        (progress < 1. && self.from != self.to)
            .then(|| self.from + (self.to - self.from) * ease_out(progress))
    }
}

fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress).powi(3)
}

impl Caret {
    /// Forgets where the cursor was, so it shows up in its next place without a glide.
    pub fn hide(&mut self) {
        self.0 = None;
    }

    /// Where to paint the cursor in this frame, when it's at `offset` in the text and `to` in the
    /// window. Asks for another frame while it's on its way.
    pub fn paint_at(
        &mut self,
        offset: usize,
        to: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Point<Pixels> {
        if cx.reduce_motion() || !SMOOTH_CURSOR.get(window, cx) {
            self.hide();
            return to;
        }
        let Some(at) = self.step(offset, to, cx.background_executor().now()) else {
            return to;
        };
        let view = window.current_view();
        each_frame(window, move |_, _, cx| {
            cx.notify(view);
            false
        });
        at
    }

    /// Where it is on its way, or `None` once it's there.
    #[cfg(test)]
    pub fn gliding(&self, cx: &App) -> Option<Point<Pixels>> {
        self.0.as_ref()?.at(cx.background_executor().now())
    }

    /// `None` when it's at `to`.
    fn step(&mut self, offset: usize, to: Point<Pixels>, now: Instant) -> Option<Point<Pixels>> {
        let glide = self.0.get_or_insert(Glide {
            offset,
            from: to,
            to,
            start: now,
        });
        if glide.offset == offset {
            // Scrolling and layout take the cursor along at once.
            glide.from += to - glide.to;
        } else {
            glide.from = glide.at(now).unwrap_or(glide.to);
            glide.offset = offset;
            glide.start = now;
        }
        glide.to = to;
        glide.at(now)
    }
}

#[cfg(test)]
mod tests;
