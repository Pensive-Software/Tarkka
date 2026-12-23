use gpui::prelude::*;

use super::{NoticeList, NoticeRow};
use crate::{Tag, Tone};

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("notice_list", "gallery", || {
            crate::Gallery::new("Notice list")
                .section(
                    "Errors, then warnings",
                    [(
                        "Three held",
                        NoticeList::new([
                            NoticeRow::new("read", Tone::Error, "Couldn't read changes")
                                .tag(Tag::new("Fixture").accent())
                                .detail(
                                    "~/code/harbor-wt/tooltip-clip is not in a sample repository",
                                )
                                .age("1m"),
                            NoticeRow::new("config", Tone::Error, "Couldn't read the settings")
                                .tag(Tag::new("Config"))
                                .detail("settings.toml:14: expected a boolean")
                                .age("4m"),
                            NoticeRow::new("unknown", Tone::Warning, "Setting ignored")
                                .tag(Tag::new("Config"))
                                .count(3)
                                .detail("`palette.blur` isn't a setting")
                                .age("4m"),
                        ])
                        .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(640., 420.),
    ]
}
