use gpui::{div, prelude::*};
use theme::dp;

use super::Breadcrumb;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("breadcrumb", "gallery", || {
            crate::Gallery::new("Breadcrumb")
                .section(
                    "Crumbs",
                    [
                        (
                            "Project and branch",
                            Breadcrumb::new(["tarkka", "feat/command-palette"]),
                        ),
                        (
                            "A file's path",
                            Breadcrumb::new(["crates", "components", "src", "palette.rs"]),
                        ),
                        ("One level", Breadcrumb::new(["docs"])),
                    ]
                    .map(|(label, crumb)| (label, crumb.into_any_element())),
                )
                .section(
                    "Fading at the start",
                    [
                        (
                            "Fits",
                            Breadcrumb::new(["crates", "ui", "row.rs"])
                                .fade_start(|colors| colors.surface_app),
                        ),
                        (
                            "Too long",
                            Breadcrumb::new(["crates", "ui", "src", "project", "timeline.rs"])
                                .fade_start(|colors| colors.surface_app),
                        ),
                    ]
                    .map(|(label, crumb)| {
                        (
                            label,
                            div().w(dp(150.)).flex().child(crumb).into_any_element(),
                        )
                    }),
                )
                .into_any_element()
        })
        .size(640., 300.),
    ]
}
