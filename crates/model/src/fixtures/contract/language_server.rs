//! The language server contract: what every `LanguageServerBackend` must do for a file open in
//! one of its servers.

use std::path::Path;

use futures::{StreamExt, executor::block_on};
use text::{Rope, SourceId, SourceStamp, TextSnapshot};

use crate::{
    FileEvent, LanguageServerBackend, ProgressSender, ServerOptions, SessionFile, Started,
    TokenRole,
};

/// What the language server checks run on: the server `provider`, started on the worktree at
/// `worktree`, with `path` opened in it with `text` and then `edited`. Both texts must hold
/// something the server has a problem with, and something it colors.
pub struct Sample<'a> {
    pub worktree: &'a Path,
    pub provider: &'a str,
    pub path: &'a Path,
    pub text: &'a str,
    pub edited: &'a str,
}

/// A check of the language server contract, run on a backend and its sample.
pub type Check = fn(&dyn LanguageServerBackend, &Sample);

/// Writes the module `$module` with a test for each check of the language server contract.
/// `$set_up` is given the check, makes a backend and a sample for it, and calls it with them.
#[macro_export]
macro_rules! language_server_contract {
    ($module:ident, $set_up:expr) => {
        $crate::language_server_contract!(
            @checks contract_tests($module, $set_up, language_server)
        );
    };
    (@checks $then:ident($($with:tt)*)) => {
        $crate::$then! { $($with)*;
            self::{
                providers_are_distinct,
                an_unknown_server_never_starts,
                a_session_answers_for_the_latest_text,
            },
        }
    };
}

/// Where a server's work goes, when no check looks at it.
fn progress() -> ProgressSender {
    futures::channel::mpsc::unbounded().0
}

#[doc(hidden)]
pub const CHECKS: &[(&str, Check)] = crate::language_server_contract!(@checks contract_table());

fn an_unknown_server_never_starts(backend: &dyn LanguageServerBackend, sample: &Sample) {
    let options = ServerOptions::new();
    assert!(
        block_on(backend.start(sample.worktree, "no-such-server", &options, progress())).is_err(),
        "an unknown server starts"
    );
}

/// A file opens once, and the server's answers and diagnostics are for its latest text, before
/// and after it changes and once it opens again.
fn a_session_answers_for_the_latest_text(backend: &dyn LanguageServerBackend, sample: &Sample) {
    let Sample {
        worktree,
        provider,
        path,
        text,
        edited,
    } = *sample;
    let options = backend
        .providers()
        .into_iter()
        .find(|known| known.id == provider)
        .into_iter()
        .flat_map(|known| known.options)
        .map(|option| (option.key.clone(), option.default_value().to_owned()))
        .collect();
    let Started { session, .. } =
        block_on(backend.start(worktree, provider, &options, progress())).unwrap();
    assert!(session.is_running());
    let source = SourceId::default();
    let snapshot = |revision, text: &str| {
        TextSnapshot::new(
            SourceStamp {
                source: source.clone(),
                revision,
            },
            &Rope::from_str(text),
        )
    };
    let (first, second) = (snapshot(0, text), snapshot(1, edited));
    let language = backend.providers()[0].languages[0].clone();
    let (mut file, mut events) = session.open(path, &language, first.clone()).unwrap();
    assert!(
        session.open(path, &language, first.clone()).is_err(),
        "a file opens twice"
    );
    answers_are_for_the_latest_text(file.as_ref(), &first);
    file.change(second.clone()).unwrap();
    answers_are_for_the_latest_text(file.as_ref(), &second);
    // Diagnostics for the first text may come before the second's.
    loop {
        match block_on(events.next()).expect("the session ends the file's events") {
            FileEvent::Diagnostics(diagnostics) if diagnostics.stamp == *second.stamp() => {
                let rope = second.rope();
                assert!(!diagnostics.value.is_empty(), "no problems in {edited:?}");
                for diagnostic in diagnostics.value {
                    text::validate_range(rope, &diagnostic.range).unwrap();
                }
                break;
            }
            FileEvent::Stopped(reason) => panic!("the server stopped: {reason}"),
            _ => {}
        }
    }
    file.saved().unwrap();
    drop(file);
    let (file, _) = session.open(path, &language, second.clone()).unwrap();
    answers_are_for_the_latest_text(file.as_ref(), &second);
}

fn providers_are_distinct(backend: &dyn LanguageServerBackend, sample: &Sample) {
    let providers = backend.providers();
    assert!(providers.iter().any(|known| known.id == sample.provider));
    for (index, known) in providers.iter().enumerate() {
        assert!(!known.id.is_empty() && !known.languages.is_empty());
        assert!(!known.group.id.is_empty() && !known.group.name.is_empty());
        for option in &known.options {
            assert!(!option.key.is_empty() && !option.choices.is_empty());
        }
        assert!(providers[..index].iter().all(|other| other.id != known.id));
    }
}

/// Hints, tokens, hovers and definitions are stamped with `latest`. Hints', tokens' and hovers'
/// offsets are in it, and a definition is in the worktree.
fn answers_are_for_the_latest_text(file: &dyn SessionFile, latest: &TextSnapshot) {
    tokens_are_ordered_and_on_the_lines_asked_for(file, latest);
    let rope = latest.rope();
    let hints = block_on(file.inlay_hints(0..rope.len_bytes())).unwrap();
    assert_eq!(hints.stamp, *latest.stamp());
    assert!(hints.value.is_sorted_by_key(|hint| hint.offset));
    for hint in hints.value {
        text::validate_range(rope, &(hint.offset..hint.offset)).unwrap();
        assert!(!hint.label.is_empty());
    }
    for offset in [0, rope.len_bytes()] {
        let hover = block_on(file.hover(offset)).unwrap();
        assert_eq!(hover.stamp, *latest.stamp());
        if let Some(range) = hover.value.and_then(|hover| hover.range) {
            text::validate_range(rope, &range).unwrap();
        }
        let definition = block_on(file.definition(offset)).unwrap();
        assert_eq!(definition.stamp, *latest.stamp());
        if let Some(definition) = definition.value {
            assert!(definition.path.is_relative(), "{definition:?}");
        }
    }
}

/// Tokens are in order without overlapping, each has a color, and asking for one line gives only
/// tokens on that line.
fn tokens_are_ordered_and_on_the_lines_asked_for(file: &dyn SessionFile, latest: &TextSnapshot) {
    let rope = latest.rope();
    let tokens = block_on(file.semantic_tokens(0..rope.len_bytes())).unwrap();
    assert_eq!(tokens.stamp, *latest.stamp());
    assert!(!tokens.value.is_empty(), "no tokens in {rope}");
    for pair in tokens.value.windows(2) {
        assert!(pair[0].bytes().end <= pair[1].bytes().start, "{pair:?}");
    }
    for token in &tokens.value {
        assert_ne!(token.role(), TokenRole::Plain);
    }
    let line = rope.byte_to_line(tokens.value[0].bytes().start);
    let start = rope.line_to_byte(line);
    let one_line = block_on(file.semantic_tokens(start..start)).unwrap();
    let on_line: Vec<_> = tokens
        .value
        .into_iter()
        .filter(|token| rope.byte_to_line(token.bytes().start) == line)
        .collect();
    assert_eq!(one_line.value, on_line);
}
