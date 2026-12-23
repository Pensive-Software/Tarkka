use gpui::{div, prelude::*};
use theme::dp;

use super::RangeSlider;

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("range_slider", "gallery", || {
            let slider = |bars: &[usize], range| {
                div()
                    .w(dp(200.))
                    .p_2p5()
                    .child(RangeSlider::new("slider", bars.to_vec(), range))
                    .into_any_element()
            };
            const MANY: &[usize] = &[11, 13, 19, 28, 42, 23, 25, 17, 6, 4];
            const FEW: &[usize] = &[0, 0, 1, 0, 0, 0, 0, 1, 1, 1];
            crate::Gallery::new("RangeSlider")
                .section(
                    "Ranges",
                    [
                        ("Everything", slider(MANY, (0, 10))),
                        ("Part of it", slider(MANY, (3, 6))),
                        ("One step", slider(MANY, (4, 5))),
                        ("Little to show", slider(FEW, (0, 10))),
                    ],
                )
                .into_any_element()
        })
        .size(960., 230.),
    ]
}
