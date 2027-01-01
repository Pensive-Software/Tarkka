//! Tarkka's side of its installer and its updates. [Velopack](https://velopack.io) packs the
//! installers and applies the updates, and only this crate knows about it.

mod installed;
mod packaged;
#[cfg(test)]
mod samples;
mod server;
mod signed;

use std::{env, sync::Arc};

use model::UpdateBackend;

pub use self::server::SERVER;
use self::{installed::Installed, packaged::Packaged};

/// What finds updates to the Tarkka running. There's none for one that Cargo built or installed.
pub fn find() -> Option<Arc<dyn UpdateBackend>> {
    if let Some(tarkka) = Installed::find() {
        return Some(Arc::new(tarkka));
    }
    Some(Arc::new(Packaged::find()?))
}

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
