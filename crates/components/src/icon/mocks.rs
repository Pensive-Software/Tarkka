use gpui::IntoElement;
use strum::VariantArray as _;
use theme::dp;

use super::{Icon, IconName};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("icon", "gallery", || {
            let named = |size: f32| {
                IconName::VARIANTS.iter().map(move |&name| {
                    (
                        <&str>::from(name),
                        Icon::new(name).exact_size(dp(size)).into_any_element(),
                    )
                })
            };
            crate::Gallery::new("Icon")
                .section("16 px", named(16.))
                .section("20 px", named(20.))
                .into_any_element()
        })
        .size(960., 520.),
    ]
}
