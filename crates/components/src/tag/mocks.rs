use gpui::IntoElement;

use super::Tag;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("tag", "gallery", || {
            crate::Gallery::new("Tag")
                .section(
                    "Kinds",
                    [
                        ("Plain", Tag::new("Git").into_any_element()),
                        ("Accent", Tag::new("Fixture").accent().into_any_element()),
                    ],
                )
                .into_any_element()
        })
        .size(640., 200.),
    ]
}
