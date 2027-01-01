use gpui::{App, SharedString, Window, div, prelude::*, size};
use theme::{ActiveTheme, Dp, dp};

use super::{MergeForm, MessagePart};

/// A form with as much room as `width` and `height`.
#[derive(IntoElement)]
struct Sample {
    id: &'static str,
    title: &'static str,
    makes: &'static str,
    room: (Dp, Dp),
    with: fn(MergeForm) -> MergeForm,
}

const ONE: Sample = Sample {
    id: "",
    title: "Merge #418 into main",
    makes: "Its 5 commits become 1 on main",
    room: (dp(440.), dp(440.)),
    with: |form| form,
};

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rem = window.rem_size();
        let body = div()
            .h(cx.density().body.line_height * MergeForm::ROWS as f32)
            .text_color(cx.theme().colors.text_faint)
            .child("Description, if you want one");
        let room = size(self.room.0.to_pixels(rem), self.room.1.to_pixels(rem));
        let [cancel, merge] = ["Esc", "Cmd Enter"].map(|keys| Some(SharedString::from(keys)));
        let form = MergeForm::new(self.id, self.title, room)
            .makes(Some(self.makes))
            .methods([["Squash"; 2], ["Merge commit", "Merge"], ["Rebase"; 2]], 0)
            .message(
                "Hold boats for late trains (#418)",
                body,
                Some(MessagePart::Title),
            )
            .keys(cancel, merge)
            .on_show_commits(|_, _| {});
        (self.with)(form)
    }
}

const STACK: Sample = Sample {
    title: "Merge 3 pull requests into main",
    makes: "Each becomes 1 commit on main. The message is for #418. The others get GitHub's own.",
    with: stack,
    ..ONE
};

fn stack(form: MergeForm) -> MergeForm {
    let pulls = [
        (418, "Hold boats for late trains"),
        (
            415,
            "Tell the harbor office which boats wait, and for how long they do",
        ),
        (412, "Read the timetable once a minute"),
    ];
    form.pulls(pulls.map(|(number, title)| (number, title.into())))
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![mock::Mock::component("merge_form", "gallery", || {
        let forms = |forms: Vec<(&'static str, Sample)>| {
            let forms = forms.into_iter();
            forms.map(|(id, form)| (id, Sample { id, ..form }.into_any_element()))
        };
        crate::Gallery::new("MergeForm")
            .section(
                "What merges",
                forms(vec![("One", ONE), ("With those under it", STACK)]),
            )
            .section(
                "What's in the way",
                forms(vec![
                    (
                        "Unsent comments and new commits",
                        Sample {
                            with: |form| {
                                let pushed = ("ragna pushed 2 commits".into(), "Show them");
                                form.unsent(2).pushed(Some(pushed))
                            },
                            ..ONE
                        },
                    ),
                    (
                        "Blocked",
                        Sample {
                            with: |form| form.blocked(Some("2 checks have to pass first")),
                            ..ONE
                        },
                    ),
                ]),
            )
            .section(
                "Merging",
                forms(vec![
                    (
                        "Under way",
                        Sample {
                            with: |form| form.merging(true),
                            ..ONE
                        },
                    ),
                    (
                        "Merged",
                        Sample {
                            with: |form| form.done(Some("Merged")),
                            ..ONE
                        },
                    ),
                    (
                        "Not merged",
                        Sample {
                            with: |form| {
                                form.failed(Some("Can't reach GitHub, so this isn't merged"))
                            },
                            ..ONE
                        },
                    ),
                ]),
            )
            .section(
                "Little room",
                forms(vec![(
                    "Narrow and low",
                    Sample {
                        room: (dp(300.), dp(260.)),
                        ..STACK
                    },
                )]),
            )
            .into_any_element()
    })]
}
