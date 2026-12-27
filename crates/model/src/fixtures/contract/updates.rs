//! The updates contract: what every `UpdateBackend` must find, and how it must download it. It
//! leaves out an install that works, since a real one starts an installer.

use std::sync::Mutex;

use crate::{Release, UpdateBackend};

/// Makes a backend for a Tarkka at 0.1.0 whose server has the releases it's given, in that order.
pub type Serve<'a> = &'a dyn Fn(&[Release]) -> Box<dyn UpdateBackend>;

/// A check of the updates contract, run on the backends it makes.
pub type Check = fn(Serve);

/// Writes the module `$module` with a test for each check of the updates contract. `$set_up` is
/// given the check, and calls it with a [`Serve`].
#[macro_export]
macro_rules! updates_contract {
    ($module:ident, $set_up:expr) => {
        $crate::updates_contract!(@checks contract_tests($module, $set_up, updates));
    };
    (@checks $then:ident($($with:tt)*)) => {
        $crate::$then! { $($with)*;
            self::{
                finds_nothing_unless_a_release_is_newer,
                finds_the_newest_with_what_each_newer_release_changed,
                a_download_only_gets_further_along,
                only_downloads_what_a_check_found,
                only_installs_what_was_downloaded,
            },
        }
    };
}

#[doc(hidden)]
pub const CHECKS: &[(&str, Check)] = crate::updates_contract!(@checks contract_table());

fn release(version: &str) -> Release {
    Release {
        version: version.into(),
        notes: format!("What {version} changed"),
    }
}

fn finds_nothing_unless_a_release_is_newer(serve: Serve) {
    assert_eq!(serve(&[]).check().unwrap(), None);
    let old = serve(&[release("0.0.9"), release("0.1.0")]);
    assert_eq!(old.check().unwrap(), None);
}

fn finds_the_newest_with_what_each_newer_release_changed(serve: Serve) {
    let backend = serve(&[
        release("0.1.0"),
        release("0.9.0"),
        release("0.10.0"),
        release("0.2.0"),
    ]);
    let found = backend.check().unwrap().expect("an update");
    assert_eq!(found.version, "0.10.0");
    let newer = ["0.10.0", "0.9.0", "0.2.0"].map(release);
    assert_eq!(found.releases, newer);
}

fn a_download_only_gets_further_along(serve: Serve) {
    let backend = serve(&[release("0.2.0")]);
    backend.check().unwrap();
    let told = Mutex::new(Vec::new());
    let progress = |share| told.lock().unwrap().push(share);
    backend.download("0.2.0", &progress).unwrap();
    let told = told.into_inner().unwrap();
    assert!(told.is_sorted(), "{told:?}");
    assert_eq!(told.last(), Some(&1.));
}

fn only_downloads_what_a_check_found(serve: Serve) {
    let backend = serve(&[release("0.2.0")]);
    backend.download("0.2.0", &|_| {}).unwrap_err();
    backend.check().unwrap();
    backend.download("0.3.0", &|_| {}).unwrap_err();
}

fn only_installs_what_was_downloaded(serve: Serve) {
    let backend = serve(&[release("0.2.0")]);
    backend.check().unwrap();
    backend.install_on_exit("0.2.0").unwrap_err();
}
