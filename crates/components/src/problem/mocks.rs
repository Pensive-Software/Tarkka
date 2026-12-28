use gpui::{div, prelude::*};
use theme::{Dp, dp};

use super::{Problem, Way};
use crate::{Button, ButtonStyle, IconName};

fn within(width: Dp, problem: Problem) -> gpui::AnyElement {
    div().w(width).child(problem).into_any_element()
}

fn sign_in(id: &'static str) -> Problem {
    let app = Way::new(IconName::GitPullRequest, "GitHub app")
        .about("Opens your browser.")
        .button(Button::new("app", "Coming soon").disabled(true));
    let cli = Way::new(IconName::SquareTerminal, "GitHub CLI")
        .about("Already installed")
        .command("gh auth login")
        .on_run("Run in terminal", |_, _| {});
    Problem::new(id, "Sign in to GitHub")
        .detail("Tarkka reads pull requests with your GitHub sign-in.")
        .way(app)
        .way(cli)
        .note("Or set GH_TOKEN and reopen Tarkka.")
        .on_retry(|_, _| {})
}

fn signing_in() -> Problem {
    let show = Button::new("show", "Show terminal").style(ButtonStyle::Outline);
    let cli = Way::new(IconName::SquareTerminal, "GitHub CLI")
        .about("Signing in, in a terminal")
        .busy()
        .button(show);
    Problem::new("busy", "Sign in to GitHub").way(cli)
}

fn update_git(id: &'static str) -> Problem {
    let update = Way::new(IconName::SquareTerminal, "Update Git")
        .about("From Git's own package archive")
        .command(
            "sudo add-apt-repository ppa:git-core/ppa && sudo apt update && sudo apt install git",
        )
        .on_run("Run in terminal", |_, _| {});
    Problem::new(id, "Git is too old").way(update)
}

fn offline(id: &'static str) -> Problem {
    Problem::new(id, "Can't reach GitHub")
        .detail("Check your internet connection.")
        .on_retry(|_, _| {})
}

fn error() -> Problem {
    Problem::new("error", "Couldn't read pull requests")
        .error("`gh` is too old to share its sign-in, so update it to 2.17 or newer")
        .on_retry(|_, _| {})
}

fn waiting() -> Problem {
    Problem::new("waiting", "GitHub's hourly limit is used up")
        .detail("Tarkka reads the list at 14:40, in 23 minutes.")
        .mark(IconName::Clock, |colors| colors.diff_modified)
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("problem", "gallery", || {
            crate::Gallery::new("Problem")
                .section(
                    "With a way to solve it",
                    [
                        ("Ways", within(dp(640.), sign_in("ways"))),
                        ("One at work", within(dp(560.), signing_in())),
                    ],
                )
                .section(
                    "In less room, what doesn't fit goes under the rest",
                    [
                        ("400", within(dp(400.), sign_in("less"))),
                        ("260", within(dp(260.), sign_in("least-beside"))),
                        ("A long command", within(dp(400.), update_git("long"))),
                    ],
                )
                .section(
                    "With none",
                    [
                        ("In Tarkka's words", within(dp(400.), offline("told"))),
                        ("A program's words", within(dp(400.), error())),
                        ("Nothing to do but wait", within(dp(400.), waiting())),
                    ],
                )
                .section(
                    "Narrow",
                    [
                        ("254", within(dp(254.), sign_in("panel").narrow(true))),
                        ("90", within(dp(90.), sign_in("narrowest").narrow(true))),
                        ("90, no way", within(dp(90.), offline("least").narrow(true))),
                    ],
                )
                .into_any_element()
        })
        .size(1300., 1640.),
    ]
}
