//! Invented comments on the reading samples.

use std::path::PathBuf;

use gpui::App;

use super::ChangedFile;
use crate::{DiffLine, ReviewComment, ReviewPlace, ReviewThread};

fn said(comments: &[(&str, &str)]) -> Vec<ReviewComment> {
    comments
        .iter()
        .map(|&(author, text)| ReviewComment {
            author: author.into(),
            text: text.into(),
        })
        .collect()
}

/// One that's too long to show in full at first.
const LONG: &str = "\
These two repeat what the timetable has. One place for both would keep them the same.

### Where each is used

1. `BOARDING` is when the gate opens, and the screens count down to it.
2. `LAST_CALL` is when the gate closes. The office changes it in a storm.

> [!WARNING]
> The keeper reads its own copy, so changing one here leaves the gate open a minute too long.

I'd move both to the timetable and pass it in:

```rust
pub struct Timetable {
    pub boarding: Minutes,
    pub last_call: Minutes,
}

impl Timetable {
    pub fn is_last_call(&self, boat: &Crossing, now: Minutes) -> bool {
        now + self.last_call >= boat.leaves() && now < boat.leaves()
    }
}
```

<details><summary>What the gate did on the day of the storm</summary>

It stayed open until 17:42, two minutes after the last boat had left.

</details>

It can wait for the next pull request if you'd rather keep this one small.";

/// A thread on `lines` lines of the file whose path ends in `file`, from the first one with
/// `text` in it.
fn on(
    files: &[ChangedFile],
    (file, text, lines): (&str, &str, usize),
    comments: &[(&str, &str)],
    cx: &App,
) -> ReviewThread {
    let file = files
        .iter()
        .find(|changed| changed.change.path.ends_with(file))
        .expect("a sample file");
    let document = file.document.read(cx).text();
    let first = document
        .lines()
        .position(|line| line.to_string().contains(text))
        .expect("a line of the sample");
    ReviewThread {
        path: file.change.path.clone(),
        place: ReviewPlace::Lines {
            first: DiffLine::New(first),
            last: DiffLine::New(first + lines - 1),
        },
        comments: said(comments),
        resolved: false,
    }
}

/// What two people said about the everyday sample, with three threads resolved.
pub fn everyday_threads(files: &[ChangedFile], cx: &App) -> Vec<ReviewThread> {
    let mut threads = vec![
        on(
            files,
            ("holds/hold.rs", "let id = field", 3),
            &[
                (
                    "mira",
                    "Could the three fields be read in one go? One of them moving would be easy to miss here.",
                ),
                (
                    "jonas",
                    "They come in *this* order in the feed, so I kept them apart. I can name the order in a comment on `read_hold`.",
                ),
            ],
            cx,
        ),
        on(
            files,
            ("holds/hold.rs", "left.sort_by_key", 1),
            &[(
                "jonas",
                "The screens show the pier first, so it should come before the id once the times are equal.\n\n```suggestion\n    left.sort_by_key(|hold| (hold.leaves(), hold.pier.number(), hold.id));\n```",
            )],
            cx,
        ),
        on(
            files,
            ("holds/hold.rs", "const LAST_CALL", 1),
            &[(
                "mira",
                "Three minutes is what the harbor office asked for. Good.",
            )],
            cx,
        ),
        on(
            files,
            ("holds/hold.rs", "Some(hold) => write!", 1),
            &[(
                "mira",
                "This names the train but not **how late** it is, which is the first thing people on the pier ask. The board already has a helper for it:\n\n```rust\nlet late = hold.minutes_left(now);\nwrite!(f, \", waiting {late} min for {}\", hold.train)\n```",
            )],
            cx,
        ),
        on(
            files,
            ("holds/hold.rs", "for screen in screens", 1),
            &[
                (
                    "jonas",
                    "A screen that's off is skipped without a log, so a broken one looks the same as a quiet one.",
                ),
                (
                    "mira",
                    "Agreed. It would be enough to log:\n\n- the screen's name\n- when it was last seen",
                ),
                ("jonas", "And the pier, so someone can walk over to it."),
            ],
            cx,
        ),
        on(
            files,
            ("events/hold_event.rs", "let text =", 1),
            &[(
                "mira",
                "Is this read out as well as shown? The time would need to be in words.\n\n| Shown | Read out |\n| ---: | --- |\n| 7:05 | five past seven |\n| 7:30 | half past seven |\n| 12:00 | noon |",
            )],
            cx,
        ),
        on(
            files,
            ("sailing/crossing.rs", "const BOARDING", 2),
            &[("jonas", LONG)],
            cx,
        ),
        on(
            files,
            ("sailing/timetable.rs", "pub fn upcoming", 1),
            &[(
                "mira",
                "A held boat can move past the next one here, so the name is a little misleading. See #402 and [the timetable rules](https://example.com/timetable).",
            )],
            cx,
        ),
    ];
    let done = |thread: ReviewThread| ReviewThread {
        resolved: true,
        ..thread
    };
    threads.push(done(on(
        files,
        ("trains/connection.rs", "pub pier: Pier", 1),
        &[
            ("nadia", "What about the summer pier? It has no number."),
            (
                "jonas",
                "It's named in the pier list, so it reads like any other.",
            ),
        ],
        cx,
    )));
    let outdated = |diff: &str, text: &str| ReviewThread {
        path: PathBuf::from("crates/ferry/src/holds/keeper.rs"),
        place: ReviewPlace::Outdated(diff.into()),
        comments: said(&[("nadia", text)]),
        resolved: true,
    };
    threads.push(outdated(
        "+    if self.holds.len() > MOST {\n+        return None;\n+    }",
        "Are you sure a limit is needed? There are only nine boats.",
    ));
    threads.push(outdated(
        "     fn end(&mut self, boat: BoatId) {\n-        self.holds.clear();\n+        self.holds.retain(|hold| hold.boat != boat);",
        "Ending one hold used to end them all. Nice catch.",
    ));
    threads
}

/// A few threads in some of the sweeping sample's files.
pub fn sweeping_threads(files: &[ChangedFile], cx: &App) -> Vec<ReviewThread> {
    const TEXTS: [&str; 3] = [
        "Should this take the pier's type too?",
        "This name still says string.",
        "The old id was shown to people. Is the new one?",
    ];
    let commented = files.iter().skip(40).step_by(83);
    commented
        .enumerate()
        .flat_map(|(index, file)| {
            let changes = &file.document.read(cx).diff().changes;
            let changed = changes.iter().filter(|change| !change.new.is_empty());
            changed
                .take(1 + index % 3)
                .enumerate()
                .map(move |(nth, change)| ReviewThread {
                    path: file.change.path.clone(),
                    place: ReviewPlace::Lines {
                        first: DiffLine::New(change.new.start),
                        last: DiffLine::New(change.new.start),
                    },
                    comments: said(&[(["mira", "jonas"][nth % 2], TEXTS[(index + nth) % 3])]),
                    resolved: false,
                })
        })
        .collect()
}
