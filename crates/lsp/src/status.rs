//! What rust-analyzer says of how it's doing, in `experimental/serverStatus`, as an item in the
//! title bar: such as that Cargo couldn't load the workspace, without which it knows little of the
//! code.

use model::{ItemAction, ItemTone, ServerItem};
use serde_json::Value;

/// A longer first line isn't a label.
const LABEL: usize = 40;
/// As much as anyone would read of it, in bytes.
const DESCRIPTION: usize = 4096;

/// The item for the status `params`, or `None` when all's well.
pub(crate) fn item(params: &Value) -> Option<ServerItem> {
    let (tone, otherwise) = match params["health"].as_str() {
        Some("error") => (ItemTone::Error, "Workspace not loaded"),
        Some("warning") => (ItemTone::Warning, "Workspace problem"),
        _ => return None,
    };
    let message = drawn(params["message"].as_str().unwrap_or_default());
    let message = message.trim();
    let (first, rest) = message.split_once('\n').unwrap_or((message, ""));
    let first = first.trim_end().trim_end_matches(['.', ':']);
    // The rest reads on from a first line that's no label.
    let (label, rest) = match first.chars().count() {
        1..=LABEL => (first, rest.trim_matches('\n')),
        _ => (otherwise, message),
    };
    Some(ServerItem {
        id: "status".into(),
        label: label.into(),
        icon: None,
        tone,
        description: (!rest.is_empty()).then(|| quoted(rest)),
        actions: vec![ItemAction {
            id: "reload".into(),
            label: "Try again".into(),
        }],
    })
}

/// `text` as a terminal would leave it, with each line only what was drawn over it last. What Cargo
/// prints has its progress in it, as [`crate::cargo_progress`] asks for that.
fn drawn(text: &str) -> String {
    let last = |line: &str| {
        let line = line.trim_end_matches('\r');
        line.rsplit('\r').next().unwrap_or_default().to_owned()
    };
    text.split('\n').map(last).collect::<Vec<_>>().join("\n")
}

/// `text` as Markdown that shows it as it is, since what's in it, such as a compiler's output, can
/// come from the repository.
fn quoted(text: &str) -> String {
    let shown = &text[..text.floor_char_boundary(DESCRIPTION)];
    let more = if shown.len() < text.len() {
        "\n…"
    } else {
        ""
    };
    let ticks = (shown.split(|char| char != '`').map(str::len)).max();
    let fence = "`".repeat(ticks.unwrap_or_default().max(2) + 1);
    format!("{fence}\n{shown}{more}\n{fence}")
}

#[cfg(test)]
mod tests;
