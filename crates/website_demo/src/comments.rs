//! What people said on the ferry company's pull requests.

use model::{
    CommentOnForge, DiffLine, ForgeId, Remark, ReviewComment, ReviewPlace, ReviewThread,
    ThreadOnForge, Verdict, Version, fixtures::reading::remark,
};

use super::{files::trees, minutes_ago};

pub(super) const PAYMENTS_DESCRIPTION: &str = "\
About 2% of card payments time out, most of them when a boat has just come in and everyone pays at \
once. The kiosk gave up after one attempt and sent people to the counter.

Now it charges the card again, up to three times, when the terminal **times out** or the bank can't \
be reached. A declined card still fails right away.

### What changes

- `payment::take` tries again, and waits longer each time
- `TerminalError` knows which failures are temporary
- The screen says that it's still trying
- `kiosk.toml` can set how often and how soon

Closes #392.
";

/// On `lines` lines of the file at `path` as `number` leaves it, from the first with `text` in it.
/// Each comment has its author, its text and how many minutes ago it was written.
fn on(
    number: usize,
    (path, text, lines): (&str, &str, usize),
    comments: &[(&str, &str, u64)],
) -> ReviewThread {
    let (_, head) = trees(number);
    let Some(Version::Text(file)) = head.get(std::path::Path::new(path)) else {
        panic!("#{number} doesn't change {path}");
    };
    let first = file.lines().position(|line| line.contains(text));
    let first = first.expect("a line of the sample");
    let written = |(nth, &(author, text, minutes)): (usize, &(&str, &str, u64))| ReviewComment {
        on_forge: Some(CommentOnForge {
            id: ForgeId(format!("comment-{number}-{path}-{first}-{nth}")),
            at: minutes_ago(minutes),
            pending: false,
        }),
        ..ReviewComment::local(author, text)
    };
    let place = ReviewPlace::Lines {
        first: DiffLine::New(first),
        last: DiffLine::New(first + lines - 1),
    };
    ReviewThread {
        on_forge: Some(ThreadOnForge {
            id: ForgeId(format!("thread-{number}-{path}-{first}")),
            can_reply: true,
            can_resolve: true,
        }),
        ..ReviewThread::local(
            path.into(),
            place,
            comments.iter().enumerate().map(written).collect(),
        )
    }
}

pub(super) fn on_payments() -> Vec<ReviewThread> {
    let on = |place, comments: &[_]| on(super::PAYMENTS, place, comments);
    vec![
        on(
            ("crates/kiosk/src/config.rs", "pub payment_attempts", 1),
            &[(
                "mira",
                "Setting this to 0 makes the `- 1` in `retry_waits` overflow. With `NonZeroUsize`, serde \
                 refuses it when the kiosk starts.\n\n```suggestion\n    pub payment_attempts: NonZeroUsize,\n```",
                62,
            )],
        ),
        on(
            ("crates/kiosk/src/payment.rs", "match terminal.charge", 1),
            &[
                (
                    "tobias",
                    "A timeout only means that we didn't hear back. The bank may have taken the \
                     money already, and then this **charges twice**.\n\nThe terminal takes an \
                     idempotency key since firmware 4.2. Could we send the order's id as one?",
                    118,
                ),
                (
                    "ragna",
                    "You're right, I thought a timeout dropped the charge. I'll add \
                     `idempotency_key` to `Charge`.",
                    95,
                ),
            ],
        ),
        on(
            ("crates/kiosk/src/retry.rs", "iter::successors", 1),
            &[(
                "tobias",
                "When the network at a harbor drops, all of its kiosks try again at the same \
                 moments. Could each wait a little more or less than the others?",
                117,
            )],
        ),
        on(
            ("crates/kiosk/src/screen.rs", "Still trying", 1),
            &[(
                "mira",
                "Most people hold a phone to the reader, so there's no card to leave in. \
                 \"Still trying. This can take a moment.\" works for both.",
                61,
            )],
        ),
        on(
            ("crates/kiosk/tests/payment.rs", "fn it_gives_up", 4),
            &[
                (
                    "tobias",
                    "This really sleeps, for 750 ms. Could `pay` set `retry_ms` to 0?",
                    116,
                ),
                ("ragna", "Yes, will do.", 94),
            ],
        ),
        ReviewThread {
            resolved: true,
            ..on(
                ("docs/kiosk.md", "`retry_ms`", 1),
                &[
                    ("mira", "Is it the same wait each time?", 200),
                    ("ragna", "It doubles. I've added that.", 190),
                ],
            )
        },
    ]
}

pub(super) fn said_on_payments() -> Vec<Remark> {
    vec![
        remark(
            "ragna",
            None,
            240,
            "From Saturday's logs: 212 of 9,480 payments timed out, and 187 of those people paid \
             at the counter a few minutes later.",
        ),
        remark(
            "tobias",
            Some(Verdict::ChangesRequested),
            115,
            "Trying again is the right fix. It just can't charge anyone twice, so that has to \
             change before this goes out. The rest is small.",
        ),
        remark(
            "mira",
            Some(Verdict::Commented),
            60,
            "I tried it with the network cable out, and it recovers well. Two small things.",
        ),
    ]
}

pub(super) fn on_shifts() -> Vec<ReviewThread> {
    vec![on(
        409,
        ("crates/rota/src/shifts.rs", "fn one_of_many", 9),
        &[(
            "leif",
            "Does this fail without the fix? Four threads may never meet in the gap. A `Barrier` \
             before `take` would make them start together.",
            300,
        )],
    )]
}

pub(super) fn on_overlaps() -> Vec<ReviewThread> {
    vec![on(
        407,
        ("crates/berths/src/calendar.rs", "let overlaps", 1),
        &[
            (
                "emil",
                "Can a boat arrive in the morning if the other one only leaves at noon?",
                400,
            ),
            (
                "leif",
                "They call each other on the radio. It works today.",
                380,
            ),
        ],
    )]
}

pub(super) fn on_axles() -> Vec<ReviewThread> {
    vec![on(
        394,
        ("crates/freight/src/weight.rs", "const AXLE_KG", 1),
        &[(
            "tobias",
            "Two axles close together may only carry 19 tonnes between them, so checking each on \
             its own isn't enough.",
            5 * 24 * 60,
        )],
    )]
}

pub(super) fn on_prices() -> Vec<ReviewThread> {
    vec![on(
        390,
        ("crates/accounts/src/price.rs", "pub fn with_tax", 1),
        &[(
            "ragna",
            "A plain `i64` is easy to get wrong: `with_tax(21)` compiles and adds 0.21%. Could it \
             be a type of its own?",
            7 * 24 * 60,
        )],
    )]
}
