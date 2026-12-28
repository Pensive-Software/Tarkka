//! Getting signed in to the forge: why it couldn't be read, and the command
//! that solves it, which runs in a terminal with a way back.

mod bar;
#[cfg(any(test, feature = "mocks"))]
mod mocks;
mod problem;

use components::Callback;
use gpui::{App, Context, Entity, EventEmitter, Subscription, Window};
use model::{ForgeSignIn, Terminal};

pub(crate) use problem::{can_try_again, title};

/// What a command gets the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The forge's command line tool, from the command that installs it here.
    Install(&'static str),
    /// A version of that tool that can share its sign-in, from the command that updates it here.
    Update(&'static str),
    /// With that tool's command for it.
    SignIn(&'static str),
}

impl Step {
    pub fn command(self) -> &'static str {
        match self {
            Step::Install(command) | Step::Update(command) | Step::SignIn(command) => command,
        }
    }
}

/// What the person asks for, which the view around the pull requests does.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Ask {
    Run(Step),
    ShowTerminal,
    /// Back to the pull requests from the terminal.
    GoBack,
}

/// The step that runs, or ran last.
struct Running {
    step: Step,
    terminal: Entity<Terminal>,
    running: bool,
    _following: Subscription,
}

pub(crate) struct SignIn {
    ask: Callback<Ask>,
    ways: ForgeSignIn,
    last: Option<Running>,
}

/// A step's command ended, so the forge may answer now.
pub(crate) struct StepEnded;

impl EventEmitter<StepEnded> for SignIn {}

impl SignIn {
    pub fn new(ask: Callback<Ask>, ways: ForgeSignIn) -> Self {
        Self {
            ask,
            ways,
            last: None,
        }
    }

    /// Follows `step`, which runs in `terminal`.
    pub fn follow(&mut self, step: Step, terminal: Entity<Terminal>, cx: &mut Context<Self>) {
        let following = cx.observe(&terminal, |this, terminal, cx| {
            let running = terminal.read(cx).is_running();
            let Some(last) = this.last.as_mut().filter(|it| it.running != running) else {
                return;
            };
            last.running = running;
            if !running {
                cx.emit(StepEnded);
            }
            cx.notify();
        });
        self.last = Some(Running {
            step,
            running: terminal.read(cx).is_running(),
            terminal,
            _following: following,
        });
        cx.notify();
    }

    /// The terminal of the last step, which may have ended.
    pub fn terminal(&self) -> Option<&Entity<Terminal>> {
        Some(&self.last.as_ref()?.terminal)
    }

    fn running(&self) -> Option<Step> {
        let last = self.last.as_ref().filter(|last| last.running)?;
        Some(last.step)
    }

    /// The step `terminal` was started for, until another one is.
    pub fn step_in(&self, terminal: &Entity<Terminal>) -> Option<Step> {
        let last = self.last.as_ref()?;
        (last.terminal == *terminal).then_some(last.step)
    }

    fn asks(&self, ask: Ask) -> impl Fn(&mut Window, &mut App) + 'static {
        let callback = self.ask.clone();
        move |window, cx| callback(ask, window, cx)
    }
}
