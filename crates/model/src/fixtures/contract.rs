//! Checks that a backend keeps the promises its trait makes, so the real backend's tests and the
//! fake's run the same ones.
//!
//! Each contract has a macro, such as [`git_contract!`](crate::git_contract), that a backend's
//! tests call once. It writes a module with one test for each check, so a check that fails is
//! reported by its name and the others still run. Each test calls the set-up it's given with the
//! check, and the set-up makes a fresh backend and sample for it, so no check sees what another
//! wrote.
//!
//! The macro's list of checks is the only one. It also builds the contract's `CHECKS`, the table
//! the tests find their check in, so a check that isn't listed is never used and fails the build
//! as dead code.

pub mod config;
pub mod forge;
pub mod git;
pub mod language_server;
pub mod pty;
pub mod recent;
pub mod updates;

/// Runs the check called `name` in `checks`, by handing it to `set_up`.
#[doc(hidden)]
pub fn run<C: Copy>(checks: &[(&str, C)], name: &str, set_up: impl FnOnce(C)) {
    let found = checks.iter().find(|(listed, _)| *listed == name);
    let (_, check) = found.unwrap_or_else(|| panic!("no check is called {name}"));
    set_up(*check);
}

/// Writes the module `$module` with a test for each check listed, which runs it from the table of
/// `$contract` on what `$set_up` makes.
#[doc(hidden)]
#[macro_export]
macro_rules! contract_tests {
    ($module:ident, $set_up:expr, $contract:ident; $($area:ident::{$($check:ident),* $(,)?}),* $(,)?) => {
        mod $module {
            #[allow(unused_imports)]
            use super::*;

            $($(
                #[test]
                fn $check() {
                    $crate::fixtures::contract::run(
                        $crate::fixtures::contract::$contract::CHECKS,
                        stringify!($check),
                        $set_up,
                    );
                }
            )*)*
        }
    };
}

/// The checks listed, by name, for [`run`] to find.
#[doc(hidden)]
#[macro_export]
macro_rules! contract_table {
    (; $($area:ident::{$($check:ident),* $(,)?}),* $(,)?) => {
        &[$($((stringify!($check), $area::$check)),*),*]
    };
}
