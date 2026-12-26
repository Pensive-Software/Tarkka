//! What the header says about the conflicts in a file, and the way to the conflict screen, which
//! settles them. Here they show in place, to read and to edit around.

use components::{Button, ButtonStyle};
use gpui::{AnyElement, Context, SharedString, div, prelude::*};
use model::{FileChange, FileKey, Source};
use theme::ActiveTheme;

use super::{MainView, MainViewEvent, half::Half};
use crate::view_callback;

impl MainView {
    pub(super) fn render_conflicts(
        &self,
        half: &Half,
        key: &FileKey,
        file: &FileChange,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if key.source != Source::Uncommitted || !file.is_conflicted() {
            return None;
        }
        let editor = half.editor.read(cx);
        let shown = (editor.document()).is_some_and(|document| document.read(cx).key() == key);
        // One that a side deleted, or whose markers are gone, has none to count.
        let says: SharedString = match editor.conflict_count() {
            1 if shown => "1 conflict".into(),
            count if shown && count > 1 => format!("{count} conflicts").into(),
            _ => "Conflict".into(),
        };
        let path = key.path.clone();
        let resolve = Button::new("resolve-conflicts", "Resolve")
            .style(ButtonStyle::Outline)
            .small()
            .on_click(view_callback(cx, move |_: &mut Self, _, cx| {
                cx.emit(MainViewEvent::ResolvePicked(path.clone()))
            }));
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .debug_selector(|| format!("conflicts-left:{says}"))
                    .text_color(cx.theme().colors.diff_modified)
                    .child(says.clone()),
            )
            .child(resolve);
        Some(controls.into_any_element())
    }
}
