use gpui::{App, SharedString, Window, div, prelude::*, size};
use theme::{ActiveTheme, Dp, dp};

use super::{Editing, ReviewForm};
use crate::ReviewMark;

/// A form with `text` in its summary, and as much room as `width` and `height`.
#[derive(IntoElement)]
struct Sample {
    id: &'static str,
    verdict: ReviewMark,
    text: &'static str,
    room: (Dp, Dp),
    with: fn(ReviewForm) -> ReviewForm,
}

const ROOM: (Dp, Dp) = (dp(440.), dp(440.));

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rem = window.rem_size();
        let written = !self.text.is_empty();
        let colors = &cx.theme().colors;
        let text = match written {
            true => div().child(self.text),
            false => div()
                .text_color(colors.text_faint)
                .child("Summary, if you want one"),
        };
        let rows = cx.density().body.line_height * ReviewForm::ROWS as f32;
        let (width, height) = self.room;
        let room = size(width.to_pixels(rem), height.to_pixels(rem));
        let [cancel, send] = ["Esc", "Cmd Enter"].map(|keys| Some(SharedString::from(keys)));
        let form = ReviewForm::new(self.id, 418, self.verdict, text.h(rows), room)
            .focused(true)
            .comments(3, 0)
            .keys(cancel, send)
            .on_show_comments(|_, _| {})
            .on_save(|_, _| {})
            .on_edit(|_, _| {})
            .on_show_commits(|_, _| {});
        (self.with)(form)
    }
}

const COMMENT: Sample = Sample {
    id: "",
    verdict: ReviewMark::Commented,
    text: "Two small things, nothing that has to wait.",
    room: ROOM,
    with: |form| form,
};
const APPROVE: Sample = Sample {
    verdict: ReviewMark::Approved,
    text: "Tried it with last Tuesday's timetable. Good to go.",
    ..COMMENT
};
const EMPTY: Sample = Sample {
    text: "",
    with: |form| form.comments(0, 0).needs_words(true),
    ..COMMENT
};

fn failed(form: ReviewForm) -> ReviewForm {
    form.failed(Some("Can't reach GitHub. Nothing was sent."))
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("review_form", "gallery", || {
            let forms = |forms: Vec<(&'static str, Sample)>| {
                let forms = forms.into_iter();
                forms.map(|(id, form)| (id, Sample { id, ..form }.into_any_element()))
            };
            crate::Gallery::new("ReviewForm")
                .section(
                    "Verdicts",
                    forms(vec![
                        ("Comment", COMMENT),
                        ("Approve", APPROVE),
                        (
                            "Ask for changes",
                            Sample {
                                verdict: ReviewMark::ChangesRequested,
                                text: "The timing is right. The pier needs naming before this goes in.",
                                ..COMMENT
                            },
                        ),
                        (
                            "Your own",
                            Sample {
                                with: |form| form.own(true),
                                ..COMMENT
                            },
                        ),
                    ]),
                )
                .section(
                    "No comments",
                    forms(vec![
                        ("Nothing to send", EMPTY),
                        (
                            "Approving",
                            Sample {
                                verdict: ReviewMark::Approved,
                                with: |form| form.comments(0, 0),
                                ..EMPTY
                            },
                        ),
                    ]),
                )
                .section(
                    "Before and after sending",
                    forms(vec![
                        (
                            "A comment and a reply aren't saved",
                            Sample {
                                with: |form| form.comments(3, 1).replies(2, 1),
                                ..COMMENT
                            },
                        ),
                        (
                            "A comment is being changed",
                            Sample {
                                with: |form| form.editing(Some(Editing::Comment)),
                                ..COMMENT
                            },
                        ),
                        (
                            "New commits",
                            Sample {
                                with: |form| {
                                    let pushed = ("ragna pushed 2 commits".into(), "Show them");
                                    form.pushed(Some(pushed)).on_show_commits(|_, _| {})
                                },
                                ..APPROVE
                            },
                        ),
                        (
                            "Sending",
                            Sample {
                                with: |form| form.sending(true),
                                ..APPROVE
                            },
                        ),
                        (
                            "Couldn't be sent",
                            Sample {
                                with: failed,
                                ..COMMENT
                            },
                        ),
                    ]),
                )
                .into_any_element()
        })
        .size(1000., 2310.),
        mock::Mock::component("review_form", "small", || {
            let small = |sample| Sample {
                room: (dp(344.), dp(196.)),
                ..sample
            };
            crate::Gallery::new("ReviewForm")
                .section(
                    "In a small window",
                    [
                        ("Writing", small(COMMENT)),
                        (
                            "Couldn't be sent",
                            small(Sample {
                                with: failed,
                                ..COMMENT
                            }),
                        ),
                    ]
                    .map(|(id, form)| (id, Sample { id, ..form }.into_any_element())),
                )
                .into_any_element()
        })
        .size(800., 360.),
    ]
}
