//! The Changes panel: the branch as a timeline, with Git's controls in its header and the commit
//! box pinned under it.

pub(super) mod amend;
mod files;
pub(super) mod header;
mod menu;
pub(crate) mod merge_commits;
pub(super) mod stash;
mod timeline;
pub(super) mod undo_line;

pub(super) use timeline::ChangesPanel;
