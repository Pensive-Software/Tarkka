//! A ferry company's project and its fourteen open pull requests, with code that compiles, for
//! people who see Tarkka for the first time. The website's demo opens it.

#![cfg(feature = "fixtures")]

mod comments;
mod files;
mod project;
#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::{App, AppContext, Entity};
use model::{
    Block, CheckState, Checks, ForgeRepository, Label, LivePullRequest, Mergeable, ProjectFile,
    ProjectId, Projects, PullRequest, PullRequestCommits, PullRequestLists, PullRequestSummary,
    PullRequests, Remark, Review, ReviewThread, Verdict, Version,
    fixtures::{
        FakeForge, FakeGit, TARKKA, as_of, line_counts, projects_with_first,
        pull_requests::{ME, pull, unsaid},
    },
};

use self::{
    comments::*,
    files::{PROJECT_FILE, trees},
};

/// Takes the place of the first sample project.
pub const FERRY: ProjectId = TARKKA;
/// The project's main worktree.
pub const ROOT: &str = "~/code/ferry";
/// The one to read first.
pub const PAYMENTS: usize = 412;

/// Under our own organization, so a link to it never leads to a stranger's account.
const REMOTE: &str = "github.com/Pensive-Software/ferry";

/// The two that change the same file, the lower one first.
const BERTHS: [usize; 2] = [405, 407];

const QUICK: (&str, [u8; 3]) = ("Quick win", [28, 140, 84]);
const BREAKING: (&str, [u8; 3]) = ("Breaking", [198, 62, 48]);
const DEPENDENCIES: (&str, [u8; 3]) = ("Dependencies", [18, 126, 150]);

struct Sample {
    summary: PullRequestSummary,
    description: &'static str,
    threads: Vec<ReviewThread>,
    remarks: Vec<Remark>,
}

/// Opened by `author`, last pushed to `hours` ago, with six checks that passed.
fn sample(
    (number, author, branch): (usize, &str, &'static str),
    title: &str,
    hours: u64,
    description: &'static str,
) -> Sample {
    let (base, head) = trees(number);
    let mut lines = (0, 0);
    for (path, new) in &head {
        let old = base.get(path).unwrap_or(&Version::Missing);
        let (added, removed) = line_counts(old, new);
        lines = (lines.0 + added, lines.1 + removed);
    }
    let summary = PullRequestSummary {
        url: format!("https://{REMOTE}/pull/{number}"),
        head: branch.into(),
        files: head.len(),
        paths: head.into_keys().collect(),
        checks: checks(0),
        ..pull(number, author, title, lines, hours)
    };
    Sample {
        summary,
        description,
        threads: Vec::new(),
        remarks: Vec::new(),
    }
}

impl Sample {
    fn with(mut self, change: impl FnOnce(&mut PullRequestSummary)) -> Self {
        change(&mut self.summary);
        self
    }

    fn label(self, (name, color): (&'static str, [u8; 3])) -> Self {
        let label = Label {
            name: name.into(),
            color,
        };
        self.with(|pull| pull.labels.push(label))
    }

    /// `days` ago.
    fn reviewed(self, by: &str, verdict: Verdict, days: u64) -> Self {
        let review = Review {
            by: by.to_string().into(),
            verdict,
            at: minutes_ago((days * 24).max(4) * 60),
        };
        self.with(|pull| pull.reviews.push(review))
    }

    fn discussed(self, threads: Vec<ReviewThread>, remarks: Vec<Remark>) -> Self {
        Self {
            threads,
            remarks,
            ..self
        }
    }
}

const CHECKS: [&str; 6] = ["fmt", "clippy", "test", "docs", "deny", "kiosk image"];

/// All of [`CHECKS`] finished, and `failed` of them failed.
fn checks(failed: usize) -> Checks {
    Checks {
        passed: CHECKS.len() - failed,
        failed,
        running: 0,
    }
}

/// Newest first.
fn samples() -> Vec<Sample> {
    use Verdict::{Approved, ChangesRequested, Commented};
    vec![
        sample(
            (PAYMENTS, "ragna", "payment-retries"),
            "Kiosk: Retry a card payment that timed out",
            1,
            PAYMENTS_DESCRIPTION,
        )
        .reviewed("mira", Commented, 0)
        .reviewed("tobias", ChangesRequested, 0)
        .discussed(on_payments(), said_on_payments()),
        sample(
            (413, "deps-bot", "jiff-0.2.46"),
            "Update jiff to 0.2.46",
            3,
            "Updates `jiff` from 0.2.44 to 0.2.46. Both are patch releases.",
        )
        .label(DEPENDENCIES),
        sample(
            (411, "amal", "signs-reconnect"),
            "Signs: Reconnect after the network drops",
            5,
            "A screen that lost its connection stayed on its last departures until someone \
             restarted it. Now it connects again after five seconds.\n\nStill a draft: I want to \
             try it on the pier first.",
        )
        .with(|pull| pull.draft = true),
        sample(
            (409, "kaito", "one-shift-one-person"),
            "Rota: Give each shift to one person",
            8,
            "`take` checked that a shift was open, let go of the lock, and took it again to write. \
             Two people who tapped at the same moment both got the shift, and one of them found \
             out at the pier.\n\nNow the check and the write are under one lock.\n\nCloses #402.",
        )
        .reviewed("leif", Commented, 0)
        .discussed(on_shifts(), Vec::new()),
        sample(
            (407, "leif", "no-double-berths"),
            "Berths: Refuse a booking that overlaps another",
            9,
            "Two boats could book the same berth for the same night. `add` now fails with the \
             booking that's in the way, so the page can say whose it is.",
        )
        .with(|pull| {
            pull.base = "berth-days".into();
            pull.base_commit = format!("{:040x}", BERTHS[0]);
        })
        .reviewed("emil", Commented, 0)
        .discussed(on_overlaps(), Vec::new()),
        sample(
            (405, "leif", "berth-days"),
            "Berths: Keep a booking's days as a range",
            10,
            "A start and a number of nights had to be turned into dates everywhere they were \
             used. A range of dates needs no arithmetic.",
        )
        .reviewed("kaito", Approved, 0),
        sample(
            (403, ME, "delays-in-each-language"),
            "Signs: Show delays in the local language",
            26,
            "Until now a delay was in English everywhere.",
        ),
        sample(
            (401, "tobias", "sail-by-the-gusts"),
            "Weather: Go by the gusts, not the average wind",
            30,
            "Last Thursday the average was 12 m/s with gusts of 19, and we let Hedda sail with a \
             limit of 17. The captain turned back.",
        )
        .label(QUICK),
        sample(
            (400, "dorte", "read-the-timetable-once"),
            "App: Read the timetable once",
            44,
            "Every search read the whole file and sorted it again.",
        )
        .with(|pull| pull.checks = checks(1)),
        sample(
            (398, "piotr", "keep-the-seat"),
            "App: Keep the seat when someone goes back a step",
            3 * 24,
            "Going back to change the number of bags lost the seat, and the good ones were often \
             gone by then.",
        ),
        sample(
            (396, ME, "whole-tonnes"),
            "Freight: Round a truck's weight up",
            5 * 24,
            "A truck of 12.9 tonnes paid for 12.",
        )
        .label(QUICK)
        .reviewed("wanda", Approved, 4),
        sample(
            (394, "wanda", "axle-limit"),
            "Freight: Weigh each axle at the ramp",
            6 * 24,
            "The ramp can hold 44 tonnes, but not all of it under one axle.",
        )
        .with(|pull| pull.conflicts = true)
        .reviewed("tobias", ChangesRequested, 5)
        .discussed(on_axles(), Vec::new()),
        sample(
            (390, "freya", "prices-in-cents"),
            "Accounts: Keep prices in cents",
            8 * 24,
            "June was off by €0.37 because prices were floats. They're whole cents now, and tax \
             rounds once for each line.\n\nEverything that makes a `Price` has to change with it.",
        )
        .label(BREAKING)
        .with(|pull| pull.checks = checks(2))
        .reviewed("ragna", ChangesRequested, 7)
        .discussed(on_prices(), Vec::new()),
        sample(
            (388, "emil", "ask-the-weather-less"),
            "Weather: Keep a forecast for ten minutes",
            9 * 24,
            "Each screen asked for the wind every few seconds, and we ran into the service's \
             limit by noon.",
        )
        .reviewed("maren", Approved, 8),
    ]
}

/// The list as the person looking gets it.
pub fn open() -> PullRequests {
    let mut pulls = PullRequests {
        me: ME.into(),
        open: samples().into_iter().map(|it| it.summary).collect(),
        unread: HashSet::from([PAYMENTS]),
    };
    for pull in &mut pulls.open {
        pull.wants_you = [PAYMENTS, 409, 401].contains(&pull.number);
        if BERTHS.contains(&pull.number) {
            pull.stack = BERTHS.into();
        }
    }
    pulls
}

/// Everything about each of [`open`].
fn full() -> Vec<PullRequest> {
    let open = open().open.into_iter();
    let full = open.zip(samples()).map(|(pull, sample)| {
        let mut full = unsaid(pull);
        for (check, name) in full.checks.iter_mut().zip(CHECKS) {
            check.name = name.into();
        }
        full.checks
            .retain(|check| check.state != CheckState::Skipped);
        for way in &mut full.ways {
            way.title = way.title.replace("from ferry/", "from Pensive-Software/");
        }
        full.description = sample.description.into();
        full.threads = sample.threads;
        full.remarks = sample.remarks;
        full.mergeable = full.mergeable.map(|_| mergeable(&full.pull));
        full
    });
    full.collect()
}

/// `main` needs an approval.
fn mergeable(pull: &PullRequestSummary) -> Mergeable {
    match pull.verdict() {
        _ if pull.conflicts => Mergeable::Blocked(Block::Conflicts),
        Some(Verdict::ChangesRequested) => Mergeable::Blocked(Block::ChangesRequested),
        Some(Verdict::Approved) => Mergeable::Ready,
        _ => Mergeable::Blocked(Block::NeedsApproval),
    }
}

fn repository() -> ForgeRepository {
    ForgeRepository {
        remote: REMOTE.into(),
        path: "Pensive-Software/ferry".into(),
        issues: format!("https://{REMOTE}/issues/"),
    }
}

/// Has the files of each of [`open`] too.
pub fn git() -> FakeGit {
    let git = FakeGit::with_first(project::repository(), project::worktrees());
    for pull in open().open {
        let (base, head) = trees(pull.number);
        git.offer(PullRequestCommits::new(&repository(), &pull), base, head);
    }
    git
}

/// The sample projects, the first one the ferry company's, which read through [`git`].
pub fn projects(cx: &mut App) -> Projects {
    let file = ProjectFile::parse(PROJECT_FILE).expect("the sample parses");
    projects_with_first(git(), file.run, cx)
}

/// The forge that has them, which every list reads from now on.
pub fn set_forge(cx: &mut App) -> Entity<PullRequestLists> {
    let forge = Arc::new(FakeForge::with_all(open(), full()));
    let lists = cx.new(|_| PullRequestLists::new(Some(forge)));
    PullRequestLists::set_global(lists.clone(), cx);
    lists
}

/// The one with that `number`, open on the forge.
pub fn live(number: usize, cx: &mut App) -> (PullRequestSummary, Entity<LivePullRequest>) {
    let pull = open().get(number).expect("it's one of the samples").clone();
    let lists = set_forge(cx);
    let live = lists.update(cx, |lists, cx| lists.open(repository(), pull.clone(), cx));
    (pull, live.expect("it has a forge"))
}

fn minutes_ago(minutes: u64) -> SystemTime {
    as_of() - Duration::from_secs(minutes * 60)
}
