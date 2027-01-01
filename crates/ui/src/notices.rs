//! How notices look, on the control they're about, as toasts and as the list the badge opens.

use std::time::Duration;

use components::{Fix, NoticeList, NoticeRow, Tag, Toast, Tone, Tooltip};
use gpui::{App, Context, Entity, Subscription, Window, div, prelude::*};
use model::{Countdown, Desktop, Detail, Notice, Notices, Origin, Severity};
use settings::{AnySetting, Category, Choice, Control, Page, Setting, Settings};
use theme::{ActiveTheme, dp};

use crate::{age::age, view_callback, view_callback_with};

pub(crate) fn tone(severity: Severity) -> Tone {
    match severity {
        Severity::Working | Severity::Neutral => Tone::Neutral,
        Severity::Success => Tone::Success,
        Severity::Warning => Tone::Warning,
        Severity::Error => Tone::Error,
    }
}

/// Fixture is blue, so a gap in the sample data never reads as a bug in the interface.
pub(crate) fn tag(origin: Origin) -> Tag {
    let tag = Tag::new(origin.label());
    if origin == Origin::Fixture {
        tag.accent()
    } else {
        tag
    }
}

pub(crate) fn tooltip(notice: &Notice, cx: &App) -> Tooltip {
    let desktop = Desktop::global(cx);
    let title = desktop.shown_in(&notice.title);
    let says = div()
        .debug_selector(|| format!("notice-tooltip:{title}"))
        .child(title.clone());
    let tooltip = Tooltip::new(says)
        .tone(tone(notice.severity))
        .tag(tag(notice.origin));
    match &notice.detail {
        Some(detail) => tooltip.detail(desktop.shown_in(&detail.to_string())),
        None => tooltip,
    }
}

fn fixes(detail: &Detail) -> impl Iterator<Item = Fix> {
    (detail.fixes.iter()).map(|fix| Fix::new(fix.how.clone(), fix.lines().to_vec()))
}

pub(crate) static CATEGORY: Category = Category::new("Notices", "Toasts and the badge");

pub(crate) static TOAST_SECONDS: Setting<u32> = Setting {
    key: "notices.toast_seconds",
    name: "Toast duration",
    description: "How long a notice shows in the corner before it folds into the badge",
    default: 3,
    control: Control::Stepper(&|_, _| {
        [2, 3, 5, 10]
            .map(|seconds| Choice::new(seconds, format!("{seconds} seconds")))
            .into()
    }),
};

pub(crate) fn declare_settings(cx: &mut App) {
    let settings: [&'static dyn AnySetting; 1] = [&TOAST_SECONDS];
    Settings::declare(Page::new(&CATEGORY, "Toasts"), settings, cx);
}

/// A toast on screen. It drains unless the pointer holds it, or the work it's about isn't over.
struct Shown {
    id: u64,
    notice: Notice,
    countdown: Countdown,
    hovered: bool,
}

impl Shown {
    fn is_working(&self) -> bool {
        self.notice.severity == Severity::Working
    }

    /// All but a success fold into the badge, so those show the time left until they do.
    fn shows_timer(&self) -> bool {
        self.notice.severity > Severity::Success
    }
}

pub(crate) struct NoticeOverlay {
    notices: Entity<Notices>,
    toasts: Vec<Shown>,
    list_open: bool,
    _subscriptions: [Subscription; 2],
}

impl NoticeOverlay {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let notices = Notices::global(cx);
        let observe = cx.observe_in(&notices, window, |this, _, window, cx| {
            this.sync(window, cx)
        });
        // A window that closes with a toast under the pointer never sees the pointer leave.
        let release = cx.on_release(|this, cx| {
            let paused = this.toasts.iter().filter(|shown| shown.countdown.held());
            let ids: Vec<u64> = paused.map(|shown| shown.id).collect();
            this.notices.update(cx, |notices, cx| {
                for id in ids {
                    notices.let_go(id, cx);
                }
            });
        });
        let mut overlay = Self {
            notices,
            toasts: Vec::new(),
            list_open: false,
            _subscriptions: [observe, release],
        };
        overlay.sync(window, cx);
        overlay
    }

    /// Counts the errors, then the warnings, then says whether their list is open.
    pub fn badge(&self, cx: &App) -> (usize, usize, bool) {
        let (errors, warnings) = self.notices.read(cx).counts();
        (errors, warnings, self.list_open)
    }

    /// Counts repeats too, for the badge to pulse at each.
    pub fn errors_reported(&self, cx: &App) -> usize {
        self.notices.read(cx).errors_reported()
    }

    pub fn toggle_list(&mut self, cx: &mut Context<Self>) {
        self.list_open = !self.list_open;
        cx.notify();
    }

    /// Adds the toasts that aren't on screen yet, turns the ones whose work is over, and drops the ones
    /// the model folded.
    fn sync(&mut self, window: &Window, cx: &mut Context<Self>) {
        let waiting = self.notices.read(cx).toasts().to_vec();
        self.toasts
            .retain(|shown| waiting.iter().any(|(id, _)| *id == shown.id));
        let total = Duration::from_secs(TOAST_SECONDS.get(window, cx).into());
        for (id, notice) in waiting {
            match self.toasts.iter_mut().find(|shown| shown.id == id) {
                Some(shown) if shown.notice == notice => continue,
                Some(shown) => shown.notice = notice,
                None => self.toasts.push(Shown {
                    id,
                    notice,
                    countdown: Countdown::new(total),
                    hovered: false,
                }),
            }
            self.drain(id, cx);
        }
        let (errors, warnings) = self.notices.read(cx).counts();
        if errors + warnings == 0 {
            self.list_open = false;
        }
        cx.notify();
    }

    fn drain(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(shown) = self.toasts.iter_mut().find(|shown| shown.id == id) else {
            return;
        };
        if shown.is_working() {
            return;
        }
        if shown.hovered {
            return self.notices.update(cx, |notices, _| notices.pause(id));
        }
        (shown.countdown).run(cx, move |this, cx| {
            this.notices
                .update(cx, |notices, cx| notices.expire(id, cx))
        });
    }

    /// Holds the toast in every window, and lets it drain again when the pointer leaves.
    fn hover(&mut self, id: u64, hovered: bool, cx: &mut Context<Self>) {
        let Some(shown) = self.toasts.iter_mut().find(|shown| shown.id == id) else {
            return;
        };
        shown.hovered = hovered;
        if shown.is_working() {
            return;
        }
        // Held means not draining, so a repeated hover event changes nothing.
        match (hovered, shown.countdown.held()) {
            (true, false) => {
                shown.countdown.hold(cx);
                self.notices.update(cx, |notices, _| notices.pause(id));
            }
            (false, true) => {
                self.notices.update(cx, |notices, _| notices.resume(id));
                self.drain(id, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn toast(&self, shown: &Shown, total: Duration, cx: &mut Context<Self>) -> Toast {
        let id = shown.id;
        let notice = &shown.notice;
        let desktop = Desktop::global(cx);
        let toast = Toast::new(
            ("toast", id as usize),
            tone(notice.severity),
            desktop.shown_in(&notice.title),
        )
        .tag(tag(notice.origin))
        .working(shown.is_working())
        .on_close(view_callback(cx, move |this: &mut Self, _, cx| {
            this.notices.update(cx, |notices, cx| notices.fold(id, cx))
        }))
        .on_hover(view_callback_with(
            cx,
            move |this: &mut Self, hovered, _, cx| this.hover(id, hovered, cx),
        ));
        let toast = match &notice.detail {
            Some(detail) if detail.plain || notice.severity <= Severity::Success => {
                toast.note(desktop.shown_in(&detail.text))
            }
            Some(detail) => toast
                .detail(desktop.shown_in(&detail.text))
                .fixes(fixes(detail))
                .copies(notice.to_string()),
            None => toast,
        };
        if !shown.shows_timer() {
            return toast;
        }
        let countdown = &shown.countdown;
        toast.timer(total, countdown.left(), countdown.running_since())
    }

    fn list(&self, cx: &mut Context<Self>) -> NoticeList {
        let notices = self.notices.read(cx);
        let now = notices.now();
        let desktop = Desktop::global(cx);
        let rows: Vec<NoticeRow> = notices
            .held()
            .into_iter()
            .map(|held| {
                let id = held.id;
                let notice = &held.notice;
                let row = NoticeRow::new(
                    ("held", id as usize),
                    tone(notice.severity),
                    desktop.shown_in(&notice.title),
                )
                .tag(tag(notice.origin))
                .count(held.count)
                .age(age(now, held.at));
                match &notice.detail {
                    Some(detail) => row
                        .detail(desktop.shown_in(&detail.text))
                        .fixes(fixes(detail))
                        .copies(notice.to_string()),
                    None => row,
                }
                .on_dismiss(view_callback(cx, move |this: &mut Self, _, cx| {
                    this.notices
                        .update(cx, |notices, cx| notices.dismiss(id, cx))
                }))
            })
            .collect();
        NoticeList::new(rows).on_clear(view_callback(cx, |this: &mut Self, _, cx| {
            this.notices.update(cx, |notices, cx| notices.clear(cx))
        }))
    }
}

/// Toasts drop in under the title bar at the top right. The list opens under the badge, and
/// hides the toasts while it's open.
impl Render for NoticeOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title_bar = cx.density().row_height + dp(12.);
        let total = Duration::from_secs(TOAST_SECONDS.get(window, cx).into());
        let corner = div()
            .absolute()
            .right_3()
            .flex()
            .flex_col()
            .items_end()
            .gap_2();
        if self.list_open {
            return corner.top(title_bar + dp(4.)).child(self.list(cx));
        }
        let toasts: Vec<Toast> = self
            .toasts
            .iter()
            .map(|shown| self.toast(shown, total, cx))
            .collect();
        corner.top(title_bar + dp(12.)).children(toasts)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

#[cfg(test)]
mod tests;
