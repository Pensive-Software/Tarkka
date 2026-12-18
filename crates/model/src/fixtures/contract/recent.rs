//! The recent contract: what every `RecentBackend` must do with the projects it remembers.

use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use crate::{RecentBackend, RecentProject};

/// A check of the recent contract, run on a backend with nothing written to it yet, remembering
/// projects at two roots. The roots must exist, since a project whose root is gone reads as
/// forgotten.
pub type Check = fn(&dyn RecentBackend, [&Path; 2]);

/// Writes the module `$module` with a test for each check of the recent contract. `$set_up` is
/// given the check, makes a backend with nothing written to it and two roots, and calls it with
/// them.
#[macro_export]
macro_rules! recent_contract {
    ($module:ident, $set_up:expr) => {
        $crate::recent_contract!(@checks contract_tests($module, $set_up, recent));
    };
    (@checks $then:ident($($with:tt)*)) => {
        $crate::$then! { $($with)*;
            self::{
                nothing_written_reads_as_empty,
                each_write_replaces_the_projects_newest_first,
            },
        }
    };
}

#[doc(hidden)]
pub const CHECKS: &[(&str, Check)] = crate::recent_contract!(@checks contract_table());

fn nothing_written_reads_as_empty(backend: &dyn RecentBackend, _: [&Path; 2]) {
    assert_eq!(backend.read().unwrap(), []);
}

fn each_write_replaces_the_projects_newest_first(backend: &dyn RecentBackend, roots: [&Path; 2]) {
    let remembered = |root: &Path, seconds| RecentProject {
        root: root.into(),
        worktree: root.join("worktree"),
        opened: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
    };
    let (older, newer) = (remembered(roots[0], 100), remembered(roots[1], 200));
    backend.write(&[older.clone(), newer.clone()]).unwrap();
    assert_eq!(backend.read().unwrap(), [newer.clone(), older]);
    backend.write(std::slice::from_ref(&newer)).unwrap();
    assert_eq!(backend.read().unwrap(), [newer]);
}
