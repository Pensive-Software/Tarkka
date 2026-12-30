//! Glides a scroll to a new offset with an ease-out, so a click or a wheel notch moves the page
//! instead of snapping it. The glide moves the page once each frame the display draws, by how
//! long it's been running. A new target mid-glide starts from where the glide was headed, so
//! notches in a row add up. A trackpad moves the page as it reports, and anything else that moves
//! the page ends the glide where the page is.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    App, Context, DispatchPhase, Div, EntityId, HitboxBehavior, ListState, Modifiers, Pixels,
    Point, ScrollEvent, ScrollHandle, Stateful, UniformListScrollHandle, Window, canvas, point,
    prelude::*,
};
use settings::{AnySetting, Control, Page, Setting, Settings};
use theme::{Dp, dp};
use web_time::Instant;

use crate::each_frame;

/// How long a wheel notch takes to glide.
pub const WHEEL_GLIDE: Duration = Duration::from_millis(150);
/// How far a line of wheel scrolling goes, as in Chrome: a notch reports three lines, by the
/// system's default, and moves the page 100 pixels at 100% zoom.
pub const WHEEL_LINE: Dp = dp(100. / 3.);

pub static SMOOTH: Setting<bool> = Setting {
    key: "scrolling.smooth",
    name: "Smooth scrolling",
    description: "Each wheel notch glides the page instead of jumping it",
    default: true,
    control: Control::Toggle,
};

pub fn declare_scroll_settings(cx: &mut App) {
    let page = Page::new(&theme::APPEARANCE, "Scrolling");
    Settings::declare(page, [&SMOOTH as &dyn AnySetting], cx);
}

/// Something that scrolls one way, whose position runs from zero at its start down to minus the
/// most it can scroll.
pub trait Scrollable: Clone + 'static {
    fn position(&self) -> Pixels;
    /// How far the content can scroll, as a positive distance.
    fn most(&self) -> Pixels;
    fn set_position(&self, position: Pixels);
    /// How far a wheel event that moved by `delta` moves it.
    fn wheeled(&self, delta: Point<Pixels>, _: Modifiers) -> Pixels {
        delta.y
    }
}

impl Scrollable for ScrollHandle {
    fn position(&self) -> Pixels {
        self.offset().y
    }

    fn most(&self) -> Pixels {
        self.max_offset().y
    }

    fn set_position(&self, top: Pixels) {
        self.set_offset(point(self.offset().x, top));
    }
}

/// A list measures its rows as it draws them, so how far it can scroll grows as it does.
impl Scrollable for ListState {
    fn position(&self) -> Pixels {
        self.scroll_px_offset_for_scrollbar().y
    }

    fn most(&self) -> Pixels {
        self.max_offset_for_scrollbar().y
    }

    fn set_position(&self, top: Pixels) {
        self.set_offset_from_scrollbar(point(Pixels::ZERO, top));
    }
}

/// Scrolls a handle left and right, by a wheel that goes that way or one with Shift held.
#[derive(Clone)]
pub(crate) struct Sideways(pub ScrollHandle);

impl Scrollable for Sideways {
    fn position(&self) -> Pixels {
        self.0.offset().x
    }

    fn most(&self) -> Pixels {
        self.0.max_offset().x
    }

    fn set_position(&self, left: Pixels) {
        self.0.set_offset(point(left, self.0.offset().y));
    }

    fn wheeled(&self, delta: Point<Pixels>, modifiers: Modifiers) -> Pixels {
        // Some systems turn a wheel sideways themselves while Shift is held.
        if modifiers.shift && delta.x == Pixels::ZERO {
            delta.y
        } else if delta.x.abs() > delta.y.abs() {
            delta.x
        } else {
            Pixels::ZERO
        }
    }
}

#[derive(Clone, Copy)]
struct Glide {
    /// Tells this glide from one that replaced it, whose frames would otherwise step it too.
    id: u64,
    from: Pixels,
    /// Where the glide was asked to end. It's kept within the content each frame rather than
    /// once, since a list measures more rows as it scrolls and can then go further.
    to: Pixels,
    /// Where the glide last put the page, to tell when something else has moved it.
    at: Pixels,
    start: Instant,
    duration: Duration,
}

struct Inner<T> {
    target: T,
    glide: Cell<Option<Glide>>,
    /// The last glide's id.
    glides: Cell<u64>,
}

/// Moves `T` smoothly. Clones share the scroll, so a listener can hold one.
#[derive(Clone)]
pub struct SmoothScroll<T: Scrollable = ScrollHandle>(Rc<Inner<T>>);

impl Default for SmoothScroll {
    fn default() -> Self {
        Self::new()
    }
}

impl SmoothScroll {
    pub fn new() -> Self {
        Self::of(ScrollHandle::new())
    }

    /// Glides a uniform list, which scrolls through the handle underneath its own.
    pub fn uniform_list(handle: &UniformListScrollHandle) -> Self {
        Self::of(handle.0.borrow().base_handle.clone())
    }

    /// The handle to track and read. Moving the page through it ends the glide.
    pub fn handle(&self) -> &ScrollHandle {
        &self.0.target
    }

    /// Scrolls `element`'s children through this, gliding each wheel notch. The element is
    /// hidden rather than scrolled, so the wheel is this one's alone. While everything in it shows,
    /// the wheel scrolls what the element is in.
    pub fn scrolls<V: 'static>(&self, element: Stateful<Div>, cx: &Context<V>) -> Stateful<Div> {
        let (scroll, wheel) = (self.clone(), self.wheel_listener(cx));
        element
            .overflow_hidden()
            .track_scroll(self.handle())
            .on_scroll(move |event, window, cx| {
                if scroll.takes(event, window) {
                    wheel(event, window, cx);
                }
            })
    }

    /// Moves the page just far enough to show all of its child at `index`, as it was last drawn.
    /// Whether it had to move.
    pub fn show_child(&self, index: usize) -> bool {
        let handle = self.handle();
        let Some(child) = handle.bounds_for_item(index) else {
            return false;
        };
        // Children keep their unscrolled bounds, so add the offset to see where one shows.
        let (page, scrolled) = (handle.bounds(), handle.offset().y);
        let to = if child.top() + scrolled < page.top() {
            page.top() - child.top()
        } else if child.bottom() + scrolled > page.bottom() {
            page.bottom() - child.bottom()
        } else {
            return false;
        };
        self.jump_to(to);
        true
    }
}

impl<T: Scrollable> SmoothScroll<T> {
    pub fn of(target: T) -> Self {
        Self(Rc::new(Inner {
            target,
            glide: Cell::new(None),
            glides: Cell::new(0),
        }))
    }

    pub(crate) fn target(&self) -> &T {
        &self.0.target
    }

    /// Whether a wheel event would move it, if it isn't at its end.
    pub(crate) fn takes(&self, event: &ScrollEvent, window: &Window) -> bool {
        self.0.target.most() > Pixels::ZERO && self.wheeled(event, window) != Pixels::ZERO
    }

    fn wheeled(&self, event: &ScrollEvent, window: &Window) -> Pixels {
        let line = WHEEL_LINE.to_pixels(window.rem_size());
        let delta = event.delta.pixel_delta(line);
        self.0.target.wheeled(delta, event.modifiers)
    }

    /// Whether a glide is still moving the page.
    pub fn is_gliding(&self) -> bool {
        self.glide().is_some()
    }

    /// Glides to position `to`, kept within the content, over `duration`.
    pub fn glide_to<V: 'static>(
        &self,
        to: Pixels,
        duration: Duration,
        window: &Window,
        cx: &Context<V>,
    ) {
        self.start(to, duration, cx.entity_id(), window, cx);
    }

    /// Moves straight to position `to`, kept within the content, ending any glide.
    pub fn jump_to(&self, to: Pixels) {
        self.stop();
        self.0.target.set_position(self.clamp(to));
    }

    /// Moves the page by `by`, and any glide with it, to make up for content that came or went above
    /// what's in sight. The next layout keeps it within the content, whose size changed too.
    pub fn shift(&self, by: Pixels) {
        let glide = self.glide();
        let target = &self.0.target;
        target.set_position((target.position() + by).min(Pixels::ZERO));
        self.0.glide.set(glide.map(|glide| Glide {
            from: glide.from + by,
            to: glide.to + by,
            at: target.position(),
            ..glide
        }));
    }

    /// Ends any glide where the page is, as before moving the page some other way.
    pub fn stop(&self) {
        self.0.glide.set(None);
    }

    /// Scrolls for a wheel event over the page, and redraws `view`, which draws it. A wheel
    /// notch glides, unless the settings turn that off, and a trackpad moves the page at once.
    pub fn wheel(&self, event: &ScrollEvent, view: EntityId, window: &Window, cx: &mut App) {
        let delta = self.wheeled(event, window);
        if delta == Pixels::ZERO {
            return;
        }
        if event.delta.precise() || !SMOOTH.get(window, cx) {
            self.jump_to(self.0.target.position() + delta);
        } else {
            self.start(self.headed() + delta, WHEEL_GLIDE, view, window, cx);
        }
        cx.notify(view);
    }

    /// Scrolls for each wheel event it's handed, and stops the event there.
    pub fn wheel_listener<V: 'static>(
        &self,
        cx: &Context<V>,
    ) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
        let (scroll, view) = (self.clone(), cx.entity_id());
        move |event, window, cx| {
            scroll.wheel(event, view, window, cx);
            cx.stop_propagation();
        }
    }

    /// A layer that takes the wheel before the element under it, for an element that scrolls
    /// itself, such as a list. Put it after that element, in a parent it fills. It hands each
    /// wheel event over it to `then` as well, as the element would have.
    pub fn wheel_layer_then<V, F>(
        &self,
        cx: &Context<V>,
        then: F,
    ) -> impl IntoElement + use<T, V, F>
    where
        V: 'static,
        F: Fn(&ScrollEvent, &mut Window, &mut App) + 'static,
    {
        let listen = self.wheel_listener(cx);
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                // Bubbling reaches the last listener first, so this one runs before the
                // element's, and stops it.
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                        then(event, window, cx);
                        listen(event, window, cx);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The running glide, which ends if something else has moved the page since it last did.
    fn glide(&self) -> Option<Glide> {
        let glide = self
            .0
            .glide
            .get()
            .filter(|glide| !moved(self.0.target.position(), glide.at));
        self.0.glide.set(glide);
        glide
    }

    /// Where the page is headed: the running glide's end, or where it is. A list may go further
    /// than it has measured, so the end is only kept within the content once the page has gone
    /// as far as it can, where a notch back should turn at once.
    pub fn headed(&self) -> Pixels {
        match self.glide() {
            Some(glide) if self.0.target.position() <= -self.0.target.most() => {
                self.clamp(glide.to)
            }
            Some(glide) => glide.to,
            None => self.0.target.position(),
        }
    }

    fn start(&self, to: Pixels, duration: Duration, view: EntityId, window: &Window, cx: &App) {
        let from = self.0.target.position();
        let id = self.0.glides.get() + 1;
        self.0.glides.set(id);
        self.0.glide.set(Some(Glide {
            id,
            from,
            to,
            at: from,
            start: cx.background_executor().now(),
            duration,
        }));
        // Each step comes just before the display draws the next frame, which shows the page
        // there, until it lands.
        let scroll = self.clone();
        each_frame(window, move |now, _, cx| {
            let Some(done) = scroll.step(id, now) else {
                return false;
            };
            cx.notify(view);
            done < 1.
        });
    }

    /// Moves the page as far along glide `id` as `now` puts it, easing out, and returns how far
    /// that is, unless another glide or a jump replaced it or something else moved the page.
    fn step(&self, id: u64, now: Instant) -> Option<f32> {
        let glide = self.glide().filter(|glide| glide.id == id)?;
        let done = (now - glide.start).div_duration_f32(glide.duration).min(1.);
        let eased = 1. - (1. - done).powi(3);
        let to = self.clamp(glide.to);
        self.0
            .target
            .set_position(glide.from + (to - glide.from) * eased);
        // Read back what the scroll took, which a list keeps within what it can scroll.
        let at = self.0.target.position();
        self.0
            .glide
            .set((done < 1.).then_some(Glide { at, ..glide }));
        Some(done)
    }

    fn clamp(&self, offset: Pixels) -> Pixels {
        offset.clamp(-self.0.target.most(), Pixels::ZERO)
    }
}

/// Whether the page is far enough from where a glide put it that something else moved it.
fn moved(top: Pixels, at: Pixels) -> bool {
    f32::from(top - at).abs() > 0.5
}

#[cfg(test)]
mod tests;
