//! What a user does in a Tarkka window, driven by keys and clicks through `ui`'s public API alone,
//! and checked against what the window draws and what Git holds after.

mod blame;
mod branches;
mod changes;
mod committing;
mod conflict_screen;
mod conflicts;
mod deleting;
mod discarding;
mod driver;
mod files_panel;
mod focus;
mod git_wanted;
mod halves;
mod making;
mod markdown;
mod menus;
#[cfg(feature = "mocks")]
mod mocks;
mod package_scripts;
mod palette;
mod panels;
mod pull_requests;
mod quitting;
mod reading;
mod rebase_screen;
mod removal;
mod reopening;
mod reverting;
mod runs;
mod server_items;
mod settings;
mod settling;
mod stashes;
mod switching;
mod syncing;
mod tabs;
mod terminals;
mod trust;
mod unchanged_files;
mod unfinished;
mod unsaved;
mod updating;
mod windows;
