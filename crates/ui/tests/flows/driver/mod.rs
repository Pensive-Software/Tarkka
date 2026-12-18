//! What a flow drives: the app it starts, its windows, and the keys it presses.

mod app;
mod keys;
mod window;

pub use app::App;
pub use keys::Key;
pub use window::{Area, Window};
