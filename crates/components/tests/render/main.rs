//! Tests that render components and look at the pixels.
//!
//! They run one at a time on the main thread, the only one macOS renders on. libtest gives each
//! `#[test]` a thread of its own, and `mock` refuses to render there.

mod status_ring;
mod subpixel;
mod timeline_row;

use libtest_mimic::{Arguments, Trial};

/// A trial for each test, named by its path as libtest names one.
macro_rules! trials {
    ($($module:ident::$test:ident),* $(,)?) => {
        vec![$(
            Trial::test(concat!(stringify!($module), "::", stringify!($test)), || {
                $module::$test();
                Ok(())
            })
        ),*]
    };
}

fn main() {
    let mut arguments = Arguments::from_args();
    // Any more and each runs on a thread libtest-mimic makes.
    arguments.test_threads = Some(1);
    let trials = trials![
        status_ring::a_half_ring_fills_to_its_stroke,
        timeline_row::the_open_commits_dot_is_centered_in_its_ring,
        timeline_row::every_node_is_centered_on_its_line,
    ];
    libtest_mimic::run(&arguments, trials).exit();
}
