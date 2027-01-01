use std::rc::Rc;

use gpui::{App, Window, div, prelude::*};
use theme::{Dp, dp};

use super::CommentCard;
use crate::{Part, ReplyBox, Said, markdown_text::image_mocks::Invented, thread::said};

const THREAD: [(&str, &str); 3] = [
    (
        "mira",
        "A screen that's off keeps the **old** text, so it shows a stale hold when it comes back. Clearing it in `Screens::at` would do.\n\n- [x] North pier\n- [ ] Mill island",
    ),
    ("jonas", "It's cleared by the keeper, see #402."),
    ("mira", "Good, then this is fine."),
];

fn aged() -> Vec<Said> {
    let said = said(&THREAD[1..]).into_iter().zip(["2h", "1h"]);
    said.map(|(said, age)| said.age(age)).collect()
}

const LONG: &str = "I ran this against last week's timetable. Two rows are wrong:\n\n| Sailing | Train | Late by | Held for | Left at | What the screens said |\n|---|---|--:|--:|---|---|\n| 09:40 North pier | 09:12 from Alder | 14 min | 10 min | 09:50 | Waiting for the 09:12, then nothing |\n| 10:05 Mill island | 09:41 from Fenwick | 6 min | 4 min | 10:09 | On time, which is wrong |\n\n## Holds that overlap\n\nWhen two trains are late for the same boat, the second hold replaces the first instead of taking the longer of the two. On Tuesday the 09:40 left while the 09:12 was still coming in.\n\n## Cancelled trains\n\nA cancelled train counts as late forever, so its boat waits the full ten minutes for nobody.\n\n1. The train is cancelled at 09:05\n2. The keeper holds the boat until 09:50\n3. The boat leaves with nobody on it\n\n> [!NOTE]\n> The office asked for cancelled trains to show on the screens too.\n\n```rust\nif train.is_cancelled() {\n    return None;\n}\n```\n\nI can open one for each if that's easier.";

/// A page's width of cards.
const WIDTH: Dp = dp(860.);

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

fn unsaved(card: CommentCard) -> CommentCard {
    let card = card.problem("Can't reach GitHub, so this isn't saved");
    changeable(card.on_fix("Try again", |_, _| {}))
}

fn changeable(card: CommentCard) -> CommentCard {
    card.open(true).on_edit(|_, _| {}).on_delete(|_, _| {})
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
                            "Being answered",
                            sample("answered", aged(), |card| {
                                let text = div().h(dp(44.)).child("Then it's covered, thanks.");
                                card.open(true).reply_box(ReplyBox::new(text).focused(true))
                            }),
                        ),
                        (
                            "Resolved",
                            sample("resolved", said(&THREAD), |card| {
                                card.resolved().on_reopen(|_, _| {})
                            }),
                        ),
                        (
                            "The same, open",
                            sample("resolved-open", aged(), |card| {
                                card.open(true).resolved().on_reopen(|_, _| {})
                            }),
                        ),
                        (
                            "Couldn't be resolved",
                            sample("not-resolved", aged(), |card| {
                                card.open(true)
                                    .problem("Can't reach GitHub, so this isn't resolved")
                                    .on_reply(|_, _| {})
                                    .on_resolve(|_, _| {})
                            }),
                        ),
                        (
                            "The same on a page 320 wide",
                            Sample {
                                id: "narrow-not-resolved",
                                said: aged(),
                                width: dp(320.),
                                with: |card| {
                                    card.open(true)
                                        .problem("Can't reach GitHub, so this isn't resolved")
                                        .on_reply(|_, _| {})
                                        .on_resolve(|_, _| {})
                                },
                            }
                            .into_any_element(),
                        ),
                        (
                            "The same, closed, on a page 420 wide",
                            Sample {
                                id: "narrow-closed",
                                said: said(&THREAD),
                                width: dp(420.),
                                with: |card| {
                                    card.problem("Can't reach GitHub, so this isn't resolved")
                                        .on_reply(|_, _| {})
                                        .on_resolve(|_, _| {})
                                },
                            }
                            .into_any_element(),
                        ),
                        (
                            "Being read in the list",
                            sample("current", said(&THREAD), |card| card.current(true)),
                        ),
                        (
                            "On the whole file",
                            sample("on-file", aged(), |card| card.on_file(true).open(true)),
                        ),
                        (
                            "The same, closed",
                            sample("on-file-closed", said(&THREAD[1..]), |card| {
                                card.on_file(true)
                            }),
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
                        (
                            "On its way",
                            sample("saving", own(), |card| card.open(true).saving()),
                        ),
                        ("Couldn't be saved", sample("unsaved", own(), unsaved)),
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
                        (
                            "The same, couldn't be saved",
                            Sample {
                                id: "narrow-unsaved",
                                said: own(),
                                width: dp(220.),
                                with: unsaved,
                            }
                            .into_any_element(),
                        ),
                        (
                            "On the whole file, on a page 420 wide",
                            Sample {
                                id: "narrow-on-file",
                                said: own(),
                                width: dp(420.),
                                with: |card| changeable(card).on_file(true).not_sent(),
                            }
                            .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(930., 2850.),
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
        mock::Mock::component("comment_card", "folded_images", || {
            let image = |state: &str| format!("![North pier](https://harbor.example/{state})\n\n");
            let folded = |id, text: String| {
                let said = said(&[("kaito", &text)]).into_iter();
                let said = said.map(|said| said.images(Some(Rc::new(Invented))));
                sample(id, said.collect(), |card| card.open(true))
            };
            let (wide, tall) = (image("1440x900"), image("600x1300"));
            let (start, rest) = LONG.split_once("\n\n").expect("paragraphs");
            crate::Gallery::new("CommentCard")
                .section(
                    "A long comment with images, folded",
                    [
                        (
                            "It starts with one",
                            folded("first", format!("{wide}{LONG}")),
                        ),
                        (
                            "Between the text",
                            folded("between", format!("{start}\n\n{tall}{rest}")),
                        ),
                        (
                            "Two, and one past what shows",
                            folded("more", format!("{wide}{start}\n\n{tall}{rest}\n\n{wide}")),
                        ),
                        (
                            "On its way, and one that can't be shown",
                            folded(
                                "unseen",
                                format!("{}{start}\n\n{}{rest}", image("slow"), image("broken")),
                            ),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(930., 2340.),
    ]
}

/// The long comment with the rest of it showing.
fn said_whole() -> Vec<Said> {
    let mut said = said(&[("kaito", LONG), ("jonas", "Both fixed.")]).into_iter();
    let long = said.next().map(|long| long.turned([Part::Rest].into()));
    long.into_iter().chain(said).collect()
}
