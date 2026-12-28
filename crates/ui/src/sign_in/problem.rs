//! Why the forge couldn't be read, with each way to solve it.

use std::time::SystemTime;

use components::{Button, ButtonStyle, IconName, Problem, Way};
use gpui::{App, SharedString};
use model::{Desktop, ForgeCli, ForgeProblem, ForgeRepository, Terminals, TokenSource};

use super::{Ask, SignIn, Step};

/// Such as "Can't reach GitHub", which what that leaves can follow.
pub(crate) fn title(problem: &ForgeProblem, repository: Option<&ForgeRepository>) -> SharedString {
    match problem {
        ForgeProblem::NoToken {
            cli: ForgeCli::Outdated { .. },
        } => "Your GitHub CLI is too old".into(),
        ForgeProblem::NoToken { .. } => "You're signed out of GitHub".into(),
        ForgeProblem::Refused { token } => match token {
            TokenSource::Variable(name) => format!("GitHub didn't accept {name}").into(),
            TokenSource::Cli => "GitHub didn't accept your sign-in".into(),
        },
        ForgeProblem::Hidden { .. } => {
            let path = repository.map_or("this repository", |found| &found.path);
            format!("GitHub won't show {path}").into()
        }
        ForgeProblem::RateLimited { me: Some(_), .. } => "GitHub's hourly limit is used up".into(),
        // This can be the limit on how fast they come, which isn't hourly.
        ForgeProblem::RateLimited { me: None, .. } => "Too many requests to GitHub".into(),
        ForgeProblem::Offline => "Can't reach GitHub".into(),
    }
}

impl SignIn {
    /// The step that solves `problem`, if a command can.
    fn step(&self, problem: &ForgeProblem) -> Option<Step> {
        match problem {
            ForgeProblem::NoToken {
                cli: ForgeCli::Missing { install },
            } => install.map(Step::Install),
            ForgeProblem::NoToken {
                cli: ForgeCli::Outdated { update, .. },
            } => update.map(Step::Update),
            ForgeProblem::NoToken {
                cli: ForgeCli::Installed,
            }
            | ForgeProblem::Refused {
                token: TokenSource::Cli,
            }
            | ForgeProblem::Hidden {
                token: TokenSource::Cli,
                ..
            } => Some(Step::SignIn(self.ways.command)),
            _ => None,
        }
    }

    /// Says why `what`, such as "the list", isn't there. Only some problems can be over right
    /// away, and [`can_try_again`] says which.
    pub fn explain(
        &self,
        what: &str,
        problem: &ForgeProblem,
        repository: Option<&ForgeRepository>,
        now: SystemTime,
        narrow: bool,
        cx: &App,
    ) -> Problem {
        let title = match problem {
            ForgeProblem::NoToken { .. } => "Sign in to GitHub".into(),
            _ => title(problem, repository),
        };
        let explained = Problem::new("forge-problem", title);
        let step = self.step(problem);
        if let Some(running) = step.and(self.running()) {
            let status = match running {
                Step::Install(_) => "Installing, in a terminal",
                Step::Update(_) => "Updating, in a terminal",
                Step::SignIn(_) => "Signing in, in a terminal",
            };
            let show = button("show-terminal", "Show terminal", IconName::SquareTerminal)
                .on_click(self.asks(Ask::ShowTerminal));
            return explained
                .detail(format!("Finish in the terminal and {what} loads here."))
                .way(cli().about(status).busy().button(show));
        }
        let explained = explained.detail(detail(what, problem, repository, now, cx));
        match problem {
            ForgeProblem::NoToken { cli: found } => {
                let cli = cli().about(match found {
                    ForgeCli::Installed => "Already installed".into(),
                    ForgeCli::Outdated { needs, .. } => {
                        format!("Too old to share your sign-in. Needs {needs} or newer.").into()
                    }
                    ForgeCli::Missing { .. } => SharedString::from("Not installed"),
                });
                let cli = match step {
                    Some(step) => self.runs(step, cli, cx),
                    None => cli.button(open_site(self.ways.site, narrow)),
                };
                explained
                    .way(app())
                    .way(cli)
                    .note(format!("Or set {} and reopen Tarkka.", self.ways.variable))
            }
            ForgeProblem::RateLimited { .. } => {
                explained.mark(IconName::Clock, |colors| colors.diff_modified)
            }
            _ => match step {
                Some(step) => explained.way(self.runs(step, cli(), cx)),
                None => explained,
            },
        }
    }

    /// Adds the command of `step` to `way`, and a button that runs it where there are terminals.
    fn runs(&self, step: Step, way: Way, cx: &App) -> Way {
        let way = way.command(step.command());
        let terminals = Terminals::try_global(cx);
        if !terminals.is_some_and(|terminals| terminals.read(cx).available()) {
            return way;
        }
        let label = match step {
            Step::Install(_) => "Install",
            Step::Update(_) => "Update",
            Step::SignIn(_) => "Run in terminal",
        };
        way.on_run(label, self.asks(Ask::Run(step)))
    }
}

fn open_site(site: &str, narrow: bool) -> Button {
    let label = match narrow {
        true => "Open its site".into(),
        false => format!("Open {site}"),
    };
    let url = format!("https://{site}");
    let open = button("get-cli", label, IconName::Globe);
    open.on_click(move |_, cx| cx.open_url(&url))
}

fn button(id: &'static str, label: impl Into<SharedString>, icon: IconName) -> Button {
    let button = Button::new(id, label).icon(icon);
    button.style(ButtonStyle::Outline)
}

fn cli() -> Way {
    Way::new(IconName::SquareTerminal, "GitHub CLI")
}

/// Signing in without the command line tool, which Tarkka can't do yet.
fn app() -> Way {
    Way::new(IconName::GitPullRequest, "GitHub app")
        .about("Opens your browser. Works with single sign-on.")
        .button(Button::new("connect-app", "Coming soon").disabled(true))
}

fn detail(
    what: &str,
    problem: &ForgeProblem,
    repository: Option<&ForgeRepository>,
    now: SystemTime,
    cx: &App,
) -> String {
    match problem {
        ForgeProblem::NoToken { .. } => {
            "Tarkka reads pull requests with your GitHub sign-in.".into()
        }
        ForgeProblem::Refused { token } => match token {
            TokenSource::Variable(_) => {
                "It expired or was revoked. Set a new one and reopen Tarkka.".into()
            }
            TokenSource::Cli => "It expired or was revoked.".into(),
        },
        ForgeProblem::Hidden { me, token } => {
            let owner = repository.and_then(|found| found.path.split('/').next());
            let owner = owner.unwrap_or("its organization");
            match token {
                TokenSource::Variable(name) => format!(
                    "It may have moved, or {me} may not have access. If {owner} uses single \
                     sign-on, the token in {name} has to be authorized there."
                ),
                TokenSource::Cli => format!(
                    "It may have moved, or {me} may not have access. If {owner} uses single \
                     sign-on, sign in again to authorize it."
                ),
            }
        }
        ForgeProblem::RateLimited { until, me } => {
            let shared = (me.as_ref())
                .map(|me| format!(" Everything signed in as {me} shares the limit."))
                .unwrap_or_default();
            let at = Desktop::global(cx).clock(*until);
            let left = minutes_left(now, *until);
            format!("Tarkka reads {what} at {at}, in {left}.{shared}")
        }
        ForgeProblem::Offline => "Check your internet connection.".into(),
    }
}

/// Whether reading again right now can go another way. After signing in, coming back to the page
/// reads it, and a variable is only read when Tarkka starts.
pub(crate) fn can_try_again(problem: &ForgeProblem) -> bool {
    matches!(problem, ForgeProblem::Hidden { .. } | ForgeProblem::Offline)
}

/// Counts the minute that has begun, and at least one.
fn minutes_left(now: SystemTime, until: SystemTime) -> String {
    let left = until.duration_since(now).unwrap_or_default();
    match left.as_secs_f32() / 60. {
        minutes if minutes <= 1. => "1 minute".into(),
        minutes => format!("{} minutes", minutes.ceil()),
    }
}
