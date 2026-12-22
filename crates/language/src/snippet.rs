//! Colors a piece of code that isn't a file's, such as one in a comment.

use std::sync::LazyLock;

use text::{Rope, SourceId, SourceStamp, TextSnapshot};

use crate::{Registry, SyntaxCancellation, SyntaxState, TokenSpan};

/// Where the language of some code is known from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LanguageHint {
    /// What someone called it, such as "rust" or "rs".
    Name(String),
    /// A file with code like it.
    Path(String),
}

/// The tokens of `text`, or none when its language isn't known. The first use of a language takes
/// a while, so this is for the background.
pub fn highlight(text: &str, hint: &LanguageHint) -> Vec<TokenSpan> {
    static REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::default);
    let selection = match hint {
        LanguageHint::Path(path) => REGISTRY.resolve(path),
        LanguageHint::Name(name) => REGISTRY.resolve_name(name),
    };
    let stamp = SourceStamp {
        source: SourceId::default(),
        revision: 0,
    };
    let snapshot = TextSnapshot::new(stamp, &Rope::from_str(text));
    SyntaxState::default()
        .tokens(
            &snapshot,
            &selection,
            &[],
            0..text.len(),
            &SyntaxCancellation::default(),
        )
        .unwrap_or_default()
}
