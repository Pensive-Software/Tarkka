use gpui::prelude::*;

use super::CommitCard;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("commit_card", "gallery", || {
            const DESCRIPTION: &str = "A train that never leaves was counted as on time, since only \
                its departure was compared.\n\n- Its arrival counts too\n- Without either it's late";
            let card = |sha: &'static str, title: &'static str| {
                CommitCard::new(sha, title).written("Ines Vale", None, "3d ago")
            };
            let long = "A paragraph that goes on for a while, about trains.\n\n".repeat(12);
            crate::Gallery::new("Commit card")
                .section(
                    "What a commit says",
                    [
                        (
                            "With a description, from a pull request",
                            card("5fa1d38", "Count a hold from the due time")
                                .description(Some(DESCRIPTION.into()))
                                .pull_request(377, |_, _| {})
                                .into_any_element(),
                        ),
                        (
                            "Only a title",
                            card("b81c6e4", "Let each platform choose which trains its board shows first")
                                .into_any_element(),
                        ),
                    ],
                )
                .section(
                    "More than fits",
                    [(
                        "Its description scrolls",
                        card("c07d92a", "Sort the board by platform")
                            .description(Some(long.into()))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(900., 860.),
    ]
}
