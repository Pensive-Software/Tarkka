use gpui::prelude::*;

use super::{Answer, AnswerButtons};
use crate::IconName;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("answer_buttons", "gallery", || {
            let sample = |label: &'static str, arrow, mirrored| {
                let answers = [None, Some(Answer::Accepted), Some(Answer::Dismissed)];
                answers.map(|answer| {
                    let word = answer.map_or("Waiting", <&str>::from);
                    let buttons = AnswerButtons::new(format!("{label}-{word}"), arrow)
                        .answer(answer)
                        .mirrored(mirrored);
                    (word, buttons.into_any_element())
                })
            };
            crate::Gallery::new("AnswerButtons")
                .section(
                    "Mirrored, for a side on the left",
                    sample("ours", IconName::ChevronsRight, true),
                )
                .section(
                    "For a side on the right",
                    sample("theirs", IconName::ChevronsLeft, false),
                )
                .into_any_element()
        })
        .size(560., 320.),
    ]
}
