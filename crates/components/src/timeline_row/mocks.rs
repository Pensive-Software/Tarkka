use gpui::prelude::*;
use strum::{IntoStaticStr, VariantArray};
use theme::dp;

use super::{LINE_COLUMN, TimelineLine, TimelineNode, TimelineRow};
use crate::{RingFill, StatusRing, gallery::Panel};

#[derive(Clone, Copy, VariantArray, IntoStaticStr)]
enum Shown {
    Nothing,
    Commit,
    Pushed,
    Older,
    Open,
    Tick,
    Ring,
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("timeline_row", "gallery", || {
            crate::Gallery::new("TimelineRow")
                .matrix(
                    "Line and node",
                    TimelineLine::VARIANTS,
                    Shown::VARIANTS,
                    |line, shown| {
                        let node = match shown {
                            Shown::Nothing => TimelineNode::None,
                            Shown::Commit => TimelineNode::Commit { pushed: false },
                            Shown::Pushed => TimelineNode::Commit { pushed: true },
                            Shown::Older => TimelineNode::Older,
                            Shown::Open => TimelineNode::Open,
                            Shown::Tick => TimelineNode::Tick,
                            Shown::Ring => TimelineNode::Mark(
                                StatusRing::new("ring", RingFill::Half)
                                    .color(|colors| colors.diff_modified)
                                    .size(dp(14.))
                                    .into_any_element(),
                            ),
                        };
                        Panel::new(
                            LINE_COLUMN + dp(8.),
                            [TimelineRow::new().h(dp(40.)).line(line).node(node)],
                        )
                        .into_any_element()
                    },
                )
                .into_any_element()
        })
        .size(960., 480.),
    ]
}
