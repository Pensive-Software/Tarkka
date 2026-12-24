use std::rc::Rc;

use gpui::{App, Window, div, prelude::*};
use markdown::Document;
use theme::{Dp, dp};

use super::CommentCard;
use crate::{Part, Said};

/// Comments by the people named, as they wrote them.
pub(crate) fn said(comments: &[(&'static str, &str)]) -> Vec<Said> {
    let said = comments
        .iter()
        .map(|&(author, text)| Said::new(author, Rc::new(Document::comment(text))));
    said.collect()
}

const THREAD: [(&str, &str); 3] = [
    (
        "mira",
        "A screen that's off keeps the **old** text, so it shows a stale hold when it comes back. Clearing it in `Screens::at` would do.\n\n- [x] North pier\n- [ ] Mill island",
    ),
    ("jonas", "It's cleared by the keeper, see #402."),
    ("mira", "Good, then this is fine."),
];

const LONG: &str = "I ran this against last week's timetable. Two rows are wrong:\n\n| Sailing | Train | Late by | Held for | Left at | What the screens said |\n|---|---|--:|--:|---|---|\n| 09:40 North pier | 09:12 from Alder | 14 min | 10 min | 09:50 | Waiting for the 09:12, then nothing |\n| 10:05 Mill island | 09:41 from Fenwick | 6 min | 4 min | 10:09 | On time, which is wrong |\n\n## Holds that overlap\n\nWhen two trains are late for the same boat, the second hold replaces the first instead of taking the longer of the two. On Tuesday the 09:40 left while the 09:12 was still coming in.\n\n## Cancelled trains\n\nA cancelled train counts as late forever, so its boat waits the full ten minutes for nobody.\n\n1. The train is cancelled at 09:05\n2. The keeper holds the boat until 09:50\n3. The boat leaves with nobody on it\n\n> [!NOTE]\n> The office asked for cancelled trains to show on the screens too.\n\n```rust\nif train.is_cancelled() {\n    return None;\n}\n```\n\nI can open one for each if that's easier.";

/// A page's width of cards.
const WIDTH: Dp = dp(860.);

/// A card on a page.
#[derive(IntoElement)]
struct Sample {
    id: &'static str,
    said: Vec<Said>,
    width: Dp,
    with: fn(CommentCard) -> CommentCard,
}

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let width = self.width.to_pixels(window.rem_size());
        let card = CommentCard::new(self.id, self.said, width);
        div().w(self.width).child((self.with)(card))
    }
}

fn sample(
    id: &'static str,
    said: Vec<Said>,
    with: fn(CommentCard) -> CommentCard,
) -> gpui::AnyElement {
    Sample {
        id,
        said,
        width: WIDTH,
        with,
    }
    .into_any_element()
}

fn changeable(card: CommentCard) -> CommentCard {
    card.changeable(|_, _| {}, |_, _| {})
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("comment_card", "gallery", || {
            let own = || {
                said(&[(
                    "You",
                    "Name the pier here too.\nIt's the first thing the office asks.",
                )])
            };
            crate::Gallery::new("CommentCard")
                .section(
                    "Someone else's",
                    [
                        ("Closed", sample("closed", said(&THREAD), |card| card)),
                        (
                            "Open",
                            sample("open", said(&THREAD), |card| card.open(true)),
                        ),
                        (
                            "Being read in the list",
                            sample("current", said(&THREAD), |card| card.current(true)),
                        ),
                    ],
                )
                .section(
                    "Your own",
                    [
                        (
                            "Not sent yet",
                            sample("not-sent", own(), |card| changeable(card).not_sent()),
                        ),
                        ("Where it can't be sent", sample("own", own(), changeable)),
                        (
                            "On a page 220 wide",
                            Sample {
                                id: "narrow",
                                said: own(),
                                width: dp(220.),
                                with: |card| changeable(card).not_sent(),
                            }
                            .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(930., 1200.),
        mock::Mock::component("comment_card", "long", || {
            let long = || said(&[("kaito", LONG), ("jonas", "Both fixed.")]);
            crate::Gallery::new("CommentCard")
                .section(
                    "A long comment",
                    [
                        ("At first", sample("folded", long(), |card| card.open(true))),
                        (
                            "All of it",
                            sample("whole", said_whole(), |card| card.open(true)),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(930., 1290.),
    ]
}

/// The long comment with the rest of it showing.
fn said_whole() -> Vec<Said> {
    let mut said = said(&[("kaito", LONG), ("jonas", "Both fixed.")]).into_iter();
    let long = said.next().map(|long| long.turned([Part::Rest].into()));
    long.into_iter().chain(said).collect()
}
