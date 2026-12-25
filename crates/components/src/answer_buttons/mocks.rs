use gpui::prelude::*;

use super::{Answer, AnswerButtons};
use crate::IconName;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("answer_buttons", "gallery", || {
            let sample = |label: &'static str, arrow, mirrored| {
                let answers = [None, Some(Answer::Accepted), Some(Answer::Dismissed)];
                let buttons = |word: &'static str, answer| {
                    AnswerButtons::new(format!("{label}-{word}"), arrow)
                        .answer(answer)
                        .mirrored(mirrored)
                };
                let answered = answers.into_iter().map(|answer| {
                    let word = answer.map_or("Waiting", <&str>::from);
                    (word, buttons(word, answer).into_any_element())
                });
                let joins = "Dismissed, to accept too";
                let joining = buttons(joins, Some(Answer::Dismissed)).joins(true);
                (answered.chain([(joins, joining.into_any_element())])).collect::<Vec<_>>()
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
        .size(740., 340.),
    ]
}
