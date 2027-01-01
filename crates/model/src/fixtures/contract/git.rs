//! The Git contract: what every `GitBackend` must do to a worktree, one area of Git to a file.

mod branches;
mod cherry_picks;
mod commits;
mod files;
mod history;
mod merges;
mod pull_requests;
mod rebases;
mod reverts;
mod settling;
mod staging;
mod stash;
mod states;
mod support;
mod trust;
mod worktrees;

use std::path::Path;

use crate::GitBackend;

pub use cherry_picks::{
    a_cherry_pick_is_committed, a_cherry_pick_settled_to_nothing_ends,
    a_run_of_cherry_picks_goes_on,
};
pub use merges::{a_merge_that_stops, merge_commit};
pub use pull_requests::a_pull_request_is_downloaded_and_read;
pub use rebases::{a_rebase_refused_partway, a_rebase_that_stops_twice};
pub use reverts::{
    a_revert_is_staged_and_taken_back, a_revert_that_conflicts_is_ended,
    a_revert_that_conflicts_is_taken_back,
};
pub use settling::{
    a_pop_says_when_a_new_file_was_left_out, a_popped_stash_is_dropped_with_its_conflicts,
    a_stashs_conflicts_are_settled_and_ended, committing_ends_a_stashs_conflicts,
};
pub use states::states;

/// A check of the Git contract, run on a backend and the main worktree of its sample.
pub type Check = fn(&dyn GitBackend, &Path);

/// Writes the module `$module` with a test for each check of the Git contract. `$set_up` is given
/// the check, makes a backend and a sample repository for it, and calls it with them.
///
/// The repository must also have a linked worktree on a branch, a branch no worktree has checked
/// out, and a remote with a branch on it. A worktree on a detached head is checked when there is
/// one. The main worktree's uncommitted files must include a modified, a new and a deleted file,
/// and its branch's commits must rename a file and delete one. An uncommitted rename is checked
/// when there is one. The checks write files, change what's staged, stash, commit, push, create and
/// switch branches, add worktrees beside the repository and remove them, delete branches, and
/// merge, aborting a merge left to finish.
#[macro_export]
macro_rules! git_contract {
    ($module:ident, $set_up:expr) => {
        $crate::git_contract!(@checks contract_tests($module, $set_up, git));
    };
    (@checks $then:ident($($with:tt)*)) => {
        $crate::$then! { $($with)*;
            worktrees::{
                lists_the_main_worktree_first,
                a_folder_is_in_the_worktree_listed_there,
                every_worktree_reads_the_project_id,
                a_worktree_is_added_with_its_branch,
                a_worktree_and_a_branch_go_unless_work_would_be_lost,
            },
            trust::{
                a_trust_key_is_made_once_and_kept,
                a_restricted_repository_is_only_read,
            },
            files::{
                a_written_file_reads_back,
                uncommitted_versions_match_the_files,
                files_are_what_is_on_disk,
                a_created_file_is_untracked_and_empty,
                a_folder_lists_what_is_directly_in_it,
                a_folder_lists_its_toml_files_as_last_written,
            },
            staging::{
                staging_shows_in_the_changes,
                a_deleted_file_leaves_the_disk_and_is_staged,
                a_deleted_folder_goes_with_its_new_files,
            },
            stash::{
                stashed_work_comes_back_as_it_was,
                a_discarded_file_is_as_committed_until_its_stash_is_popped,
                a_stash_sets_a_created_file_aside_and_brings_it_back,
            },
            history::{
                commit_versions_match_the_changes,
                earlier_commits_stop_at_the_count,
                earlier_commits_leave_out_merges_when_asked,
                a_base_the_repository_lacks_is_reported_and_guessed,
                a_commit_is_read_by_itself_listed_or_not,
                changed_paths_are_those_of_every_commit_asked_for,
                each_line_is_from_the_commit_that_last_changed_it,
                the_history_has_every_commit_the_changes_list,
            },
            commits::{
                committing_takes_what_is_staged,
                a_committed_new_file_leaves_the_uncommitted_files,
                the_newest_commit_is_amended_and_undone,
            },
            branches::{
                a_new_branch_is_checked_out_and_switched_back_from,
                the_upstream_has_every_commit_after_a_push,
                a_clone_and_a_new_repository_open_where_they_were_made,
            },
            merges::{
                a_merge_left_to_finish_is_aborted_and_a_merge_of_nothing_new_is_done,
            },
        }
    };
}

#[doc(hidden)]
pub const CHECKS: &[(&str, Check)] = crate::git_contract!(@checks contract_table());
