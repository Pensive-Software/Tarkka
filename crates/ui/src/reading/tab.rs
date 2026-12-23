//! The view as a tab of the project's main view, named by what it reads.

use components::IconName;
use gpui::{App, FocusHandle, SharedString};
use model::short_sha;

use super::{ReadingView, Subject};
use crate::project::TabItem;

impl TabItem for ReadingView {
    fn label(&self, _: &App) -> SharedString {
        match &self.subject {
            Subject::PullRequest { number, .. } => format!("#{number}").into(),
            Subject::Commit { .. } => "Commit".into(),
            Subject::Uncommitted => "Uncommitted".into(),
        }
    }

    fn sha(&self, _: &App) -> Option<SharedString> {
        match &self.subject {
            Subject::Commit { sha, .. } => Some(short_sha(sha).to_owned().into()),
            _ => None,
        }
    }

    fn icon(&self) -> IconName {
        IconName::Rows3
    }

    fn focus(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus_handle.clone())
    }
}
