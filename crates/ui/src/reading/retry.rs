//! How trying to read files again goes, for the button on each one that couldn't be read.

use std::time::Duration;

use components::{Button, Tone};
use gpui::{Context, Task};

use super::{ReadingEvent, ReadingView};
use crate::{control_notice::NOTICE_FOR, slow_load::SLOW};

#[derive(Default)]
pub(super) enum Retry {
    #[default]
    Idle,
    /// Started just now, so there's no spinner yet.
    Asked {
        _slow: Task<()>,
    },
    Slow,
    /// Some still couldn't be read, which shows for a moment.
    Failed {
        _clear: Task<()>,
    },
}

impl Retry {
    fn is_running(&self) -> bool {
        matches!(self, Retry::Asked { .. } | Retry::Slow)
    }

    /// `button`, showing how it goes.
    pub fn shown_on(&self, button: Button) -> Button {
        button
            .disabled(self.is_running())
            .busy(matches!(self, Retry::Slow))
            .outcome(match self {
                Retry::Failed { .. } => Tone::Error,
                _ => Tone::Neutral,
            })
    }
}

impl ReadingView {
    /// Asks for the files to be read again.
    pub(super) fn try_again(&mut self, cx: &mut Context<Self>) {
        let slow = self.retry_after(SLOW, Retry::Slow, cx);
        self.retry = Retry::Asked { _slow: slow };
        cx.emit(ReadingEvent::ReadAgain);
        cx.notify();
    }

    /// Ends a try, now that the files were read and some of them `failed` or none did.
    pub(super) fn tried_again(&mut self, failed: bool, cx: &mut Context<Self>) {
        if !self.retry.is_running() {
            return;
        }
        self.retry = match failed {
            false => Retry::Idle,
            true => Retry::Failed {
                _clear: self.retry_after(NOTICE_FOR, Retry::Idle, cx),
            },
        };
    }

    /// Goes on to `next` after a while, unless something else happens before then.
    fn retry_after(&self, wait: Duration, next: Retry, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                this.retry = next;
                cx.notify();
            })
            .ok();
        })
    }
}
