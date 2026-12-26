//! State that ends once the window stops drawing what it's for.

use gpui::{ElementId, Window};

/// Keeps what `keep` returns for as long as every frame draws the element this is called in, and
/// drops it once one doesn't. `keep` gets what the last frame kept.
pub(crate) fn keep_while_drawn<T: 'static>(
    id: impl Into<ElementId>,
    window: &mut Window,
    keep: impl FnOnce(Option<T>) -> T,
) {
    window.with_global_id(id.into(), |id, window| {
        window.with_element_state(id, |kept, _| ((), keep(kept)))
    })
}
