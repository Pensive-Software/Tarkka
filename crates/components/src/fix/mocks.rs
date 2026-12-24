use gpui::prelude::*;

use super::Fix;
use crate::{NoticeList, NoticeRow, Tag, Toast, Tone};

const TITLE: &str = "Git 2.34.1 is too old";
const DETAIL: &str = "Tarkka needs Git 2.36 or newer, and /usr/bin/git is 2.34.1.";

fn fixes() -> [Fix; 3] {
    [
        Fix::new(
            "On Ubuntu, run:",
            [
                "sudo add-apt-repository ppa:git-core/ppa",
                "sudo apt update && sudo apt install git",
            ],
        ),
        Fix::new("On Windows, see:", ["git-scm.com/install/windows"]),
        Fix::new("Or ask whoever set up this machine.", [""; 0]),
    ]
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("fix", "gallery", || {
            crate::Gallery::new("Fix")
                .section(
                    "Commands, an address, and neither",
                    [
                        (
                            "In a toast",
                            Toast::new("toast", Tone::Error, TITLE)
                                .tag(Tag::new("Git"))
                                .detail(DETAIL)
                                .fixes(fixes())
                                .into_any_element(),
                        ),
                        (
                            "In the notice list",
                            NoticeList::new([NoticeRow::new("row", Tone::Error, TITLE)
                                .tag(Tag::new("Git"))
                                .detail(DETAIL)
                                .fixes(fixes())
                                .age("1m")])
                            .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(860., 460.),
    ]
}
