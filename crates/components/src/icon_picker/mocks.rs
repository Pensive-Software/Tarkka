use gpui::{div, prelude::*};
use theme::{ColorRole, dp};

use super::IconPicker;
use crate::IconName;

const ICONS: &[IconName] = &[
    IconName::Filter,
    IconName::Folder,
    IconName::Tag,
    IconName::User,
    IconName::Eye,
    IconName::Star,
    IconName::Bug,
    IconName::Zap,
    IconName::Rocket,
    IconName::Shield,
];

const COLORS: &[ColorRole] = &[
    |colors| colors.text_muted,
    |colors| colors.accent_fg,
    |colors| colors.diff_added,
    |colors| colors.diff_removed,
];

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("icon_picker", "gallery", || {
            let picker = |icon, color| {
                // Room for the menu, which hangs under its control.
                div()
                    .relative()
                    .w(dp(250.))
                    .h(dp(130.))
                    .child(
                        div()
                            .relative()
                            .h(dp(4.))
                            .child(IconPicker::new(ICONS, COLORS, icon, color)),
                    )
                    .into_any_element()
            };
            crate::Gallery::new("IconPicker")
                .section(
                    "States",
                    [
                        ("Picked", picker(Some(1), 2)),
                        ("An icon that isn't one of these", picker(None, 0)),
                    ],
                )
                .into_any_element()
        })
        .size(640., 280.),
    ]
}
