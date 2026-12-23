use gpui::IntoElement;

use super::Kbd;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("kbd", "gallery", || {
            crate::Gallery::new("Kbd")
                .section(
                    "Keys",
                    [
                        "Tab",
                        "Enter",
                        "Ctrl K",
                        "Ctrl Shift O",
                        "↑↓",
                        "←→",
                        "Ctrl ,",
                    ]
                    .map(|keys| (keys, Kbd::new(keys).into_any_element())),
                )
                .section(
                    "Bright",
                    ["Space", "Shift Space", "?"]
                        .map(|keys| (keys, Kbd::new(keys).bright(true).into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 280.),
    ]
}
