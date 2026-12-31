//! The icon of a pull request, for whether it's open, a draft, merged or closed.

use components::{Icon, IconName};
use gpui::Hsla;
use model::{PullRequestState, PullRequestSummary};
use theme::ThemeColors;

pub(crate) fn pull_request_icon(pull: &PullRequestSummary, colors: &ThemeColors) -> Icon {
    let name = match pull.state {
        PullRequestState::Open if pull.draft => IconName::GitPullRequestDraft,
        PullRequestState::Open => IconName::GitPullRequest,
        PullRequestState::Merged => IconName::GitMerge,
        PullRequestState::Closed => IconName::GitPullRequestClosed,
    };
    Icon::new(name).color(pull_request_color(pull, colors))
}

pub(crate) fn pull_request_color(pull: &PullRequestSummary, colors: &ThemeColors) -> Hsla {
    match pull.state {
        PullRequestState::Open if pull.draft => colors.text_muted,
        PullRequestState::Open => colors.diff_added,
        PullRequestState::Merged => colors.merged,
        PullRequestState::Closed => colors.diff_removed,
    }
}
