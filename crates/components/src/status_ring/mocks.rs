use gpui::prelude::*;
use strum::{IntoStaticStr, VariantArray};
use theme::{ColorRole, dp};

use super::{RingFill, StatusRing};

#[derive(Clone, Copy, VariantArray, IntoStaticStr)]
enum Status {
    Added,
    Modified,
    Removed,
}

impl Status {
    fn color(self) -> ColorRole {
        match self {
            Status::Added => |colors| colors.diff_added,
            Status::Modified => |colors| colors.diff_modified,
            Status::Removed => |colors| colors.diff_removed,
        }
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("status_ring", "gallery", || {
            let ring = |status: Status, fill: RingFill, size: f32| {
                StatusRing::new("ring", fill)
                    .color(status.color())
                    .size(dp(size))
                    .into_any_element()
            };
            crate::Gallery::new("StatusRing")
                .matrix(
                    "File, 12 px",
                    RingFill::VARIANTS,
                    Status::VARIANTS,
                    |fill, status| ring(status, fill, 12.),
                )
                .matrix(
                    "Node, 14 px",
                    RingFill::VARIANTS,
                    Status::VARIANTS,
                    |fill, status| ring(status, fill, 14.),
                )
                .section(
                    "Locked",
                    [("Has to stay staged", {
                        let locked = StatusRing::new("ring", RingFill::Checked).locked(true);
                        locked.color(Status::Added.color()).into_any_element()
                    })],
                )
                .into_any_element()
        })
        .size(640., 560.),
    ]
}
