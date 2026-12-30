//! Time that runs out unless it's held, timed by the executor's clock so a test can step it.

use std::time::Duration;

use gpui::{App, Context, Task};
use web_time::Instant;

/// How much of some time is left, such as a toast's, and while it runs, the task that acts once
/// it runs out. It starts held.
pub struct Countdown {
    left: Duration,
    /// While it runs: since when, and the task that acts once `left` runs out.
    running: Option<(Instant, Task<()>)>,
}

impl Countdown {
    pub fn new(left: Duration) -> Self {
        Self {
            left,
            running: None,
        }
    }

    pub fn held(&self) -> bool {
        self.running.is_none()
    }

    /// The time left when it last started running, or now while it's held.
    pub fn left(&self) -> Duration {
        self.left
    }

    /// When it last started running, by the executor's clock, unless it's held.
    pub fn running_since(&self) -> Option<Instant> {
        self.running.as_ref().map(|(since, _)| *since)
    }

    /// The seconds left now, rounded up, and 1 until whatever holds this acts on the end of it.
    pub fn seconds_left(&self, cx: &App) -> u64 {
        let left = self.left_at(cx.background_executor().now());
        (left.as_secs_f32().ceil() as u64).max(1)
    }

    fn left_at(&self, now: Instant) -> Duration {
        match &self.running {
            Some((since, _)) => self.left.saturating_sub(now.duration_since(*since)),
            None => self.left,
        }
    }

    /// Stops the time, keeping what's left of it.
    pub fn hold(&mut self, cx: &App) {
        self.left = self.left_at(cx.background_executor().now());
        self.running = None;
    }

    /// Lets the rest of the time run, then calls `then` on the entity that holds this.
    pub fn run<T: 'static>(
        &mut self,
        cx: &mut Context<T>,
        then: impl FnOnce(&mut T, &mut Context<T>) + 'static,
    ) {
        let left = self.left;
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            this.update(cx, then).ok();
        });
        self.running = Some((cx.background_executor().now(), task));
    }
}
