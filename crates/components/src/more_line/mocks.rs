use gpui::{div, prelude::*};
use theme::dp;

use super::MoreLine;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("more_line", "gallery", || {
            let line = |line: MoreLine| div().w(dp(360.)).child(line).into_any_element();
            crate::Gallery::new("MoreLine")
                .section(
                    "States",
                    [
                        ("At rest", line(MoreLine::new("rest", "Show 9 more lines"))),
                        ("Opened", line(MoreLine::new("opened", "Show less"))),
                    ],
                )
                .into_any_element()
        })
        .size(820., 240.),
    ]
}
