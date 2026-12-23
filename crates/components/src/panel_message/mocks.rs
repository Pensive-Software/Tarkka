use gpui::{div, prelude::*};
use theme::dp;

use super::PanelMessage;

fn panel(message: PanelMessage) -> gpui::AnyElement {
    div()
        .w(dp(280.))
        .h(dp(260.))
        .child(message)
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("panel_message", "gallery", || {
            crate::Gallery::new("PanelMessage")
                .section(
                    "States",
                    [
                        (
                            "Loading",
                            panel(PanelMessage::loading("loading", "Reading changes")),
                        ),
                        (
                            "Failed",
                            panel(PanelMessage::failed(
                                "failed",
                                "Couldn't read changes",
                                "`git status --porcelain=v2 -z` failed in ~/work/monorepo: \
                                 fatal: unable to read tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904",
                            )
                            .on_retry(|_, _| {})),
                        ),
                        (
                            "Failed, short",
                            panel(PanelMessage::failed(
                                "short",
                                "Couldn't open projects.rs",
                                "fatal: bad object 6284693",
                            )
                            .on_retry(|_, _| {})),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(960., 380.),
    ]
}
