//! Tarkka's side of its installer and its updates. [Velopack](https://velopack.io) packs the
//! installers and applies the updates, and only this crate knows about it.

mod installed;

use std::env;

pub use installed::Installed;

/// Answers the installer when it's what started Tarkka. While it installs or uninstalls, it runs
/// Tarkka with arguments of its own and waits for it to exit, so this must come before anything
/// reads the command line. It exits the process then, and otherwise lets Tarkka start.
pub fn answer_installer() {
    // Velopack panics on an argument that isn't Unicode, which a path can be. The installer's own
    // arguments always are.
    if !env::args_os().all(|argument| argument.into_string().is_ok()) {
        return;
    }
    velopack::VelopackApp::build()
        // On Windows, applying an update closes every running Tarkka, so starting a second one
        // mustn't do it.
        .set_auto_apply_on_startup(false)
        .run();
}
