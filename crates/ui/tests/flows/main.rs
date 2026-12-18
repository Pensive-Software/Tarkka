//! What a user does in a Tarkka window, driven by keys and clicks through `ui`'s public API alone,
//! and checked against what the window draws and what Git holds after.

mod branches;
mod changes;
mod driver;
mod focus;
mod making;
mod menus;
#[cfg(feature = "mocks")]
mod mocks;
mod palette;
mod pushes;
mod removal;
mod runs;
mod settings;
mod terminals;
mod trust;
mod windows;
