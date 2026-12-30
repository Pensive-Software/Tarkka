use gpui::prelude::*;

use super::{ReviewMark, Reviewer, ReviewsCard};

fn reviewer(name: &'static str, mark: ReviewMark) -> Reviewer {
    Reviewer {
        name: name.into(),
        mark,
        age: "15w".into(),
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("reviews_card", "gallery", || {
            let several = ReviewsCard::new(vec![
                reviewer("noor", ReviewMark::ChangesRequested),
                reviewer("leif", ReviewMark::Approved),
                reviewer("amal", ReviewMark::Commented),
                reviewer("emil", ReviewMark::Dismissed),
                reviewer("noah", ReviewMark::Requested),
            ])
            .pushed(Some("4w".into()));
            let one = ReviewsCard::new(vec![reviewer("leif", ReviewMark::Approved)]);
            crate::Gallery::new("ReviewsCard")
                .section(
                    "Reviews",
                    [
                        ("Every kind, then commits", several.into_any_element()),
                        ("One", one.into_any_element()),
                    ],
                )
                .into_any_element()
        })
        .size(960., 320.),
    ]
}
