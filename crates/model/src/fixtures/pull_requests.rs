//! Invented open pull requests for a ferry company's software: a busy repository's 154, and a small
//! one's five. None of them follows a real pull request, and a new one shouldn't either.

use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use super::{HOUR, as_of, reading::on_forge};
use crate::{
    Block, ChangedPaths, Check, CheckState, Checks, CommitOnForge, DiffLine, ForgeId, Label, Merge,
    MergeMethod, Mergeable, MergedBy, PullRequest, PullRequestCommits, PullRequestPart,
    PullRequestState, PullRequestSummary, PullRequests, Remark, Review, ReviewComment, ReviewPlace,
    ReviewThread, StateChange, Verdict,
};

pub(super) const ME: &str = "vera";

/// The files in [`branch_files`].
const CALENDAR: &str = "crates/berths/src/calendar.rs";
const SEATS: &str = "crates/app/src/seats.rs";

const ON_HOLD: (&str, [u8; 3]) = ("On hold", [176, 98, 12]);
const QUICK: (&str, [u8; 3]) = ("Quick win", [28, 140, 84]);
const BREAKS: (&str, [u8; 3]) = ("Breaks kiosks", [198, 62, 48]);
const DESIGN: (&str, [u8; 3]) = ("Design", [124, 80, 214]);
const HARBOR: (&str, [u8; 3]) = ("From a harbor", [18, 126, 150]);

/// A pull request with nothing said about it, updated and pushed `hours` ago.
pub(super) fn pull(
    number: usize,
    author: &str,
    title: &str,
    lines: (usize, usize),
    hours: u64,
) -> PullRequestSummary {
    PullRequestSummary {
        id: ForgeId(format!("pull-{number}")),
        number,
        url: format!("https://github.com/ferry/ferry/pull/{number}"),
        title: title.to_string().into(),
        author: author.to_string().into(),
        state: PullRequestState::Open,
        draft: false,
        base: "main".into(),
        base_commit: format!("{:040x}", 0xba5e),
        head: format!("{author}/{number}").into(),
        head_commit: format!("{number:040x}"),
        head_ref: format!("refs/pull/{number}/head"),
        added: lines.0,
        removed: lines.1,
        files: 1 + (lines.0 + lines.1) / 40,
        paths: ChangedPaths::default(),
        labels: Vec::new(),
        updated: ago(hours),
        pushed: ago(hours),
        checks: passed(12),
        conflicts: false,
        reviews: Vec::new(),
        wants_you: false,
        stack: Vec::new(),
    }
}

fn ago(hours: u64) -> SystemTime {
    as_of() - Duration::from_secs(hours * HOUR)
}

pub(super) fn passed(passed: usize) -> Checks {
    Checks {
        passed,
        ..Checks::default()
    }
}

pub(super) fn failed(passed: usize, failed: usize) -> Checks {
    Checks {
        passed,
        failed,
        running: 0,
    }
}

pub(super) fn review(by: &str, verdict: Verdict, days: u64) -> Review {
    Review {
        by: by.to_string().into(),
        verdict,
        at: ago((days * 24).max(4)),
    }
}

/// The parts the samples set one at a time.
impl PullRequestSummary {
    fn with(mut self, change: impl FnOnce(&mut Self)) -> Self {
        change(&mut self);
        self
    }

    /// Changes a file in each of `folders`.
    fn touching(self, folders: &[&str]) -> Self {
        let paths = folders.iter().map(|folder| match *folder {
            "src" => "src/main.rs".into(),
            folder => format!("crates/{folder}/src/lib.rs").into(),
        });
        self.with(|pull| pull.paths = paths.collect())
    }

    /// Changes the file at `path` too.
    fn also(self, path: &str) -> Self {
        self.with(|pull| {
            let paths = pull.paths.paths().iter().cloned();
            pull.paths = paths.chain([path.into()]).collect();
        })
    }

    fn labels(self, labels: &[(&'static str, [u8; 3])]) -> Self {
        let label = |&(name, color): &(&'static str, [u8; 3])| Label {
            name: name.into(),
            color,
        };
        self.with(|pull| pull.labels = labels.iter().map(label).collect())
    }

    fn checks(self, checks: Checks) -> Self {
        self.with(|pull| pull.checks = checks)
    }

    fn reviews(self, reviews: Vec<Review>) -> Self {
        self.with(|pull| pull.reviews = reviews)
    }

    fn merged(self) -> Self {
        self.with(|pull| pull.state = PullRequestState::Merged)
    }

    /// Only what [`PullRequest::stack`] has of it.
    pub(super) fn brief(self) -> Self {
        Self {
            paths: ChangedPaths::default(),
            labels: Vec::new(),
            pushed: self.updated,
            checks: Checks::default(),
            conflicts: false,
            reviews: Vec::new(),
            wants_you: false,
            stack: Vec::new(),
            ..self
        }
    }
}

/// The newest of the busy repository's, which show every state one can be in.
fn newest() -> Vec<PullRequestSummary> {
    use Verdict::{Approved, ChangesRequested, Commented, Dismissed};
    vec![
        pull(
            913,
            "ragna",
            "Kiosk: Take contactless at the old machines",
            (342, 44),
            1,
        )
        .touching(&["kiosk"])
        .checks(Checks {
            passed: 9,
            failed: 0,
            running: 3,
        }),
        pull(
            906,
            "leif",
            "Berths: Swap two bookings by dragging",
            (136, 18),
            1,
        )
        .touching(&["berths", "app"])
        .labels(&[DESIGN])
        .checks(passed(11))
        .with(|pull| {
            pull.draft = true;
            pull.base = "free-berths".into();
        }),
        pull(
            911,
            "amal",
            "Signs: Count down in seconds for the last minute",
            (47, 17),
            2,
        )
        .touching(&["signs"])
        .labels(&[QUICK])
        .reviews(vec![review("maren", Approved, 0)]),
        pull(
            899,
            "leif",
            "Berths: Suggest a free berth nearby, with how long the walk is from \
             there to each of the ticket offices",
            (1464, 89),
            3,
        )
        .touching(&["berths"])
        .checks(passed(12))
        .reviews(vec![review("emil", Commented, 1)])
        .with(|pull| pull.base = "berth-clashes".into()),
        pull(
            908,
            "dorte",
            "App: Share a trip with whoever is picking you up",
            (711, 419),
            6,
        )
        .touching(&["app"])
        .checks(failed(10, 2)),
        pull(
            891,
            "leif",
            "Berths: Warn when two boats want the same one",
            (286, 32),
            7,
        )
        .touching(&["berths"])
        .also(CALENDAR)
        .checks(passed(12))
        .reviews(vec![
            review("emil", Approved, 1),
            review("kaito", Approved, 2),
        ])
        .with(|pull| pull.base = "berth-calendar".into()),
        pull(
            884,
            "leif",
            "Berths: Keep a calendar for each one",
            (737, 1096),
            9,
        )
        .touching(&["berths", "rota"])
        .checks(passed(12))
        .reviews(vec![
            review("kaito", Approved, 2),
            review("emil", Dismissed, 3),
        ]),
        pull(
            902,
            "kaito",
            "Rota: Trade a shift without phoning the office",
            (400, 173),
            10,
        )
        .touching(&["rota"])
        .checks(passed(12))
        .reviews(vec![
            review("leif", Approved, 1),
            review("noor", ChangesRequested, 2),
            review("amal", Commented, 3),
        ]),
        pull(
            904,
            "wanda",
            "Freight: Spread the heavy lorries over the deck",
            (335, 9),
            14,
        )
        .touching(&["freight"])
        .labels(&[ON_HOLD])
        .checks(failed(8, 4))
        .with(|pull| {
            pull.draft = true;
            pull.conflicts = true;
            pull.base = "ramp-scales".into();
        }),
        pull(
            897,
            "wanda",
            "Freight: Weigh a lorry at the ramp",
            (591, 28),
            15,
        )
        .touching(&["freight", "kiosk"])
        .checks(failed(11, 1))
        .reviews(vec![review("tobias", ChangesRequested, 2)])
        .with(|pull| pull.conflicts = true),
        pull(
            889,
            "emil",
            "Weather: Read the buoy instead of the airport",
            (25, 309),
            19,
        )
        .touching(&["weather"])
        .reviews(vec![
            review("maren", ChangesRequested, 2),
            review("ragna", Commented, 4),
        ]),
        pull(893, "ragna", "Retire the paper price list", (0, 602), 26)
            .touching(&["kiosk", "accounts"])
            .labels(&[QUICK])
            .checks(passed(12))
            .reviews(vec![review("wanda", Approved, 1)]),
        pull(
            878,
            "joaquin",
            "Accounts: Close the month even if a kiosk is offline",
            (207, 404),
            2 * 24,
        )
        .touching(&["accounts", "kiosk"])
        .labels(&[BREAKS])
        .checks(failed(9, 3))
        .with(|pull| pull.conflicts = true),
        pull(
            870,
            ME,
            "Signs: Show the name of the crossing in the language of its harbor",
            (42, 35),
            3 * 24,
        )
        .touching(&["signs"])
        .checks(passed(12)),
        pull(
            865,
            "freya",
            "Move every price into one place",
            (3783, 6400),
            4 * 24,
        )
        .touching(&["accounts", "kiosk", "app", "freight"])
        .labels(&[BREAKS, ON_HOLD])
        .checks(failed(6, 6))
        .reviews(vec![review("ragna", ChangesRequested, 5)])
        .with(|pull| pull.conflicts = true),
        pull(
            861,
            "piotr",
            "App: Remember which side of the deck someone likes",
            (126, 29),
            6 * 24,
        )
        .touching(&["app"])
        .also(SEATS)
        .labels(&[HARBOR])
        .reviews(vec![review("dorte", Commented, 7)]),
        pull(
            852,
            "noor",
            "Kiosk: Skip the questions when nobody is in the queue",
            (253, 128),
            8 * 24,
        )
        .touching(&["kiosk"])
        .checks(passed(12))
        .reviews(vec![review("ragna", Dismissed, 9)]),
        pull(
            846,
            "tobias",
            "Weather: Stop calling a light breeze a gale",
            (29, 10),
            11 * 24,
        )
        .touching(&["weather"])
        .labels(&[QUICK])
        .checks(passed(12)),
        pull(
            833,
            ME,
            "Freight: Print the ramp number on the booking",
            (25, 0),
            15 * 24,
        )
        .touching(&["freight"])
        .checks(passed(12))
        .reviews(vec![review("wanda", Approved, 16)]),
        pull(
            820,
            "ilka",
            "Rota: Count the walk between ships as work",
            (128, 33),
            20 * 24,
        )
        .touching(&["rota"])
        .checks(failed(11, 1))
        .reviews(vec![
            review("kaito", ChangesRequested, 21),
            review("leif", Approved, 24),
        ]),
        pull(807, "maren", "Draw the sea at night", (127, 412), 27 * 24)
            .touching(&["app", "signs"])
            .labels(&[DESIGN])
            .with(|pull| pull.draft = true),
        pull(
            791,
            "dorte",
            "Signs: Survive a week without the network",
            (2744, 379),
            34 * 24,
        )
        .touching(&["signs", "weather"])
        .checks(failed(10, 2))
        .with(|pull| pull.conflicts = true),
    ]
}

/// What the rest are called, each with a thing from [`THINGS`] in place of `{}`.
const TITLES: &[(&str, &str)] = &[
    ("kiosk", "Kiosk: Explain {} in large print"),
    ("signs", "Signs: Add {} to the evening loop"),
    ("app", "App: Search for {} by name"),
    ("rota", "Rota: Plan {} two weeks ahead"),
    ("weather", "Weather: Compare {} with last winter"),
    ("freight", "Freight: Keep {} off the top deck"),
    ("accounts", "Accounts: Report {} by harbor"),
    ("berths", "Berths: Reserve room for {}"),
    ("app", "Cache {} for trips without signal"),
    ("kiosk", "Kiosk: Undo {} at the last step"),
    ("accounts", "Round {} the same way twice"),
    ("signs", "Signs: Drop {} after midnight"),
    ("weather", "Rename {} in the forecast feed"),
    ("freight", "Freight: Label {} at the ramp"),
    ("berths", "Berths: Move {} in a storm"),
];
const THINGS: &[&str] = &[
    "life jackets",
    "deck chairs",
    "hot meals",
    "dog cabins",
    "horse boxes",
    "camper vans",
    "winter crossings",
    "unpaid fines",
    "guide dogs",
    "spare keys",
    "fog delays",
    "staff rooms",
    "quay lights",
    "safety drills",
    "seal tours",
    "loading ramps",
];

/// A number under `below` that looks random and is the same on every run, a different one for each
/// `draw`.
fn mixed(index: usize, draw: usize, below: usize) -> usize {
    let mut mixed = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ draw as u64;
    for _ in 0..2 {
        mixed = (mixed ^ (mixed >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    }
    ((mixed >> 33) % below as u64) as usize
}

/// The older ones, numbered down from the newest, spread the same way on every run.
fn older(count: usize) -> Vec<PullRequestSummary> {
    const OTHERS: &[&str] = &[
        "maren", "tobias", "ilka", "piotr", "amal", "dorte", "kaito", "wanda", "joaquin", "freya",
        "emil", "noor",
    ];
    (0..count)
        .map(|index| {
            let mixed = |draw, below| mixed(index, draw, below);
            let (folder, title) = TITLES[index % TITLES.len()];
            let title = title.replace("{}", THINGS[index % THINGS.len()]);
            let author = match mixed(1, 10) {
                0 | 1 => "leif",
                2 => "ragna",
                _ => OTHERS[mixed(2, OTHERS.len())],
            };
            // Most are small, and each doubling of the size is about as common as the last.
            let up_to = |draw| mixed(draw + 1, 4 << mixed(draw, 9));
            let lines = match index {
                38 => (9_310, up_to(12)),
                _ => (1 + up_to(3), up_to(12)),
            };
            let days = 36 + index as u64 * 3;
            let conflicts = mixed(5, 3) == 0;
            let labels: &[_] = match mixed(6, 9) {
                0 => &[ON_HOLD],
                1 => &[HARBOR],
                2 => &[QUICK],
                3 => &[DESIGN],
                4 if conflicts => &[BREAKS],
                _ => &[],
            };
            let checks = match mixed(7, 3) {
                0 => {
                    let wrong = 1 + mixed(8, 4);
                    failed(12 - wrong, wrong)
                }
                _ => passed(12),
            };
            let reviews = match mixed(9, 8) {
                0 => vec![review("kaito", Verdict::ChangesRequested, days + 1)],
                1 => vec![review("emil", Verdict::Approved, days)],
                2 => vec![review("maren", Verdict::Approved, days + 5)],
                3 => vec![review("wanda", Verdict::Commented, days)],
                _ => Vec::new(),
            };
            pull(780 - index * 5, author, &title, lines, days * 24)
                .touching(&[folder])
                .labels(labels)
                .checks(checks)
                .reviews(reviews)
                .with(|pull| {
                    pull.conflicts = conflicts;
                    pull.draft = mixed(11, 7) == 0;
                })
        })
        .collect()
}

/// As they read once every part is in, with those numbered in `wanted` waiting for a review and
/// each of `stacks` on each other.
fn read(mut open: Vec<PullRequestSummary>, wanted: &[usize], stacks: &[&[usize]]) -> PullRequests {
    for pull in &mut open {
        pull.wants_you = wanted.contains(&pull.number);
        let stack = stacks.iter().find(|stack| stack.contains(&pull.number));
        pull.stack = stack.map_or(Vec::new(), |stack| stack.to_vec());
    }
    let mut pulls = PullRequests::default();
    pulls.add(PullRequestPart {
        me: ME.into(),
        total: open.len(),
        pulls: open,
        next: None,
    });
    pulls
}

/// A repository with 154 open. Many conflict or fail their checks, and a few are huge.
pub fn busy() -> PullRequests {
    let mut open = newest();
    open.extend(older(154 - open.len()));
    let mut pulls = read(
        open,
        &[902, 889, 846],
        &[&[884, 891, 899, 906], &[897, 904], &[902]],
    );
    pulls.unread = HashSet::from([911, 889]);
    pulls
}

/// The ones that merged under those of [`busy`] with the same `stack`, the first to merge first.
pub(super) fn merged() -> Vec<PullRequestSummary> {
    let under = |pull: PullRequestSummary, stack: &[usize]| {
        pull.merged().with(|pull| pull.stack = stack.to_vec())
    };
    let berths = [884, 891, 899, 906];
    vec![
        under(
            pull(868, "ilka", "Berths: Name every berth once", (88, 61), 90),
            &berths,
        ),
        under(
            pull(
                876,
                "ilka",
                "Berths: Read the harbor's own map",
                (412, 20),
                70,
            ),
            &berths,
        ),
        under(
            pull(880, "kaito", "Rota: Give each shift an owner", (96, 12), 60),
            &[902],
        ),
    ]
}

/// Puts `full`, which is [`everyday_pull`], third of the five open ones in its stack. One under it
/// has merged, and the last is a draft.
pub fn stack(full: &mut PullRequest) {
    let by_ragna = |number, title, lines, hours| pull(number, "ragna", title, lines, hours);
    let stack = [
        by_ragna(409, "Read the trains from the station", (120, 8), 50).merged(),
        by_ragna(412, "Keep one clock for boats and trains", (64, 31), 26),
        by_ragna(415, "Tell the harbor when a train is late", (150, 12), 20),
        full.pull.clone(),
        by_ragna(421, "Show the wait on every pier", (87, 9), 2),
        by_ragna(424, "Let the office end a hold by hand", (41, 0), 1)
            .with(|pull| pull.draft = true),
    ];
    let open = stack.iter().skip(1).map(|pull| pull.number);
    full.pull.stack = open.collect();
    full.stack = stack.map(PullRequestSummary::brief).into();
}

/// Whether `commits` are those of one in [`busy`], [`merged`] or [`small`].
pub(super) fn is_listed(commits: &PullRequestCommits) -> bool {
    let listed = busy().open.into_iter().chain(small().open);
    let mut listed = listed.chain(merged());
    listed.any(|pull| pull.base_commit == commits.base && pull.head_commit == commits.head)
}

/// The files the person's own branch changes, which some of [`busy`]'s change too.
pub fn branch_files() -> HashSet<PathBuf> {
    HashSet::from([CALENDAR.into(), SEATS.into()])
}

/// `pull` before anyone says a word, with a check for each it counts and one that was skipped.
pub fn unsaid(pull: PullRequestSummary) -> PullRequest {
    const NAMES: [&str; 12] = [
        "lint",
        "format",
        "kiosk",
        "signs",
        "app",
        "rota",
        "weather",
        "freight",
        "accounts",
        "berths",
        "docs",
        "a whole day",
    ];
    let Checks {
        passed,
        failed,
        running,
    } = pull.checks;
    let states = [
        (CheckState::Failed, failed),
        (CheckState::Running, running),
        (CheckState::Passed, passed),
    ];
    let states = states
        .into_iter()
        .flat_map(|(state, count)| std::iter::repeat_n(state, count));
    let check = |(name, state): (&'static str, _)| Check {
        name: name.into(),
        state,
        started: (state != CheckState::Skipped).then_some(pull.pushed),
        ended: matches!(state, CheckState::Passed | CheckState::Failed)
            .then(|| pull.pushed + Duration::from_secs(200 + 10 * name.len() as u64)),
        log: Some(format!("{}/checks/{}", pull.url, name.replace(' ', "-"))),
        required: false,
    };
    PullRequest {
        me: ME.into(),
        description: String::new(),
        checks: (NAMES.into_iter().zip(states))
            .chain([("release", CheckState::Skipped)])
            .map(check)
            .collect(),
        commits: vec![CommitOnForge {
            sha: pull.head_commit.clone(),
            author: pull.author.clone(),
        }],
        waiting_on: pull.wants_you.then(|| ME.into()).into_iter().collect(),
        threads: Vec::new(),
        remarks: Vec::new(),
        stack: Vec::new(),
        can: StateChange::open_to(&pull, false).to_vec(),
        mergeable: (pull.is_up_for_review()).then_some(match pull.conflicts {
            true => Mergeable::Blocked(Block::Conflicts),
            false => Mergeable::Ready,
        }),
        queue: None,
        ways: vec![
            Merge {
                method: MergeMethod::Squash,
                title: format!("{} (#{})", pull.title, pull.number),
                body: String::new(),
            },
            Merge {
                method: MergeMethod::MergeCommit,
                title: format!(
                    "Merge pull request #{} from ferry/{}",
                    pull.number, pull.head
                ),
                body: pull.title.to_string(),
            },
            Merge {
                method: MergeMethod::Rebase,
                title: String::new(),
                body: String::new(),
            },
        ],
        merged: (pull.state == PullRequestState::Merged).then(|| MergedBy {
            name: pull.author.clone(),
            at: pull.updated,
        }),
        pull,
    }
}

/// One of [`busy`]'s with everything said about it: a thread in each kind of place, one of them
/// not sent yet, and a remark from each reviewer and a bot.
pub fn discussed() -> PullRequest {
    let thread = |place, comments: &[(&str, &str)]| {
        let comments = comments.iter();
        let comments = comments.map(|&(author, text)| ReviewComment::local(author, text));
        ReviewThread::local("crates/rota/src/lib.rs".into(), place, comments.collect())
    };
    let mut threads = on_forge(vec![
        thread(
            ReviewPlace::Lines {
                first: DiffLine::New(11),
                last: DiffLine::New(13),
            },
            &[
                ("noor", "Two people can take the same shift here."),
                ("kaito", "The second one is turned down now."),
            ],
        ),
        thread(
            ReviewPlace::Outdated("-    swap(a, b);\n+    trade(a, b);".into()),
            &[("leif", "Could this say who asked?")],
        ),
        thread(
            ReviewPlace::File,
            &[(ME, "Trades and shifts could be a file each.")],
        ),
    ]);
    let unsent = threads[2].comments[0].on_forge.as_mut();
    unsent.expect("it was just put there").pending = true;
    let remark = |author: &str, verdict, days: u64, text: &str| Remark {
        id: ForgeId(format!("remark-{author}")),
        author: author.into(),
        by_bot: author == "tide-bot",
        text: text.into(),
        at: ago(days * 24),
        verdict,
    };
    let pull = busy().get(902).expect("it's one of the newest").clone();
    let mut merged = merged().into_iter();
    let under = merged.find(|merged| merged.stack == pull.stack);
    let under = under.expect("one merged under it");
    PullRequest {
        description: "Two people agree on a trade, and the *office* only hears about it.".into(),
        threads,
        remarks: vec![
            remark("tide-bot", None, 5, "Every line that changed is tested."),
            remark("dorte", None, 4, "The night crew asked for this too."),
            remark(
                "amal",
                Some(Verdict::Commented),
                3,
                "I only read the messages.",
            ),
            remark(
                "noor",
                Some(Verdict::ChangesRequested),
                2,
                "Close, apart from the double trade.",
            ),
            remark("leif", Some(Verdict::Approved), 1, ""),
        ],
        stack: vec![under.brief(), pull.clone().brief()],
        ..unsaid(pull)
    }
}

/// The one [`super::reading::everyday`] has the files of.
pub(super) fn everyday_pull() -> PullRequestSummary {
    pull(418, "ragna", "Hold boats for late trains", (342, 44), 1)
}

/// A repository with five open, two of them stacked.
pub fn small() -> PullRequests {
    let open = vec![
        pull(27, ME, "Ring the bell by itself at noon", (48, 6), 2)
            .checks(Checks {
                passed: 3,
                failed: 0,
                running: 2,
            })
            .with(|pull| {
                pull.draft = true;
                pull.base = "bell-clock".into();
            }),
        pull(26, ME, "Tell the bell what time it is", (113, 0), 4).checks(passed(5)),
        pull(24, "amal", "Keep the bees away from the lamp", (9, 21), 30)
            .checks(failed(4, 1))
            .reviews(vec![review(ME, Verdict::ChangesRequested, 1)]),
        pull(
            21,
            "noor",
            "A website for the lighthouse",
            (2_460, 0),
            5 * 24,
        )
        .checks(passed(5))
        .with(|pull| pull.conflicts = true),
        pull(19, ME, "Log who climbed the stairs", (77, 18), 8 * 24)
            .checks(passed(5))
            .reviews(vec![review("noor", Verdict::Approved, 7)]),
    ]
    .into_iter()
    .map(|pull| pull.touching(&["src"]))
    .collect();
    read(open, &[], &[&[26, 27]])
}
