use language::{
    Registry, SyntaxCancellation, SyntaxState, TREE_SITTER_LANGUAGES, TokenRole, TokenSpan,
};
use text::{Rope, SourceId, SourceStamp, TextSnapshot};

use super::*;

fn snapshot(source: &str) -> TextSnapshot {
    let stamp = SourceStamp {
        source: SourceId::default(),
        revision: 0,
    };
    TextSnapshot::new(stamp, &Rope::from_str(source))
}

fn has_role(source: &str, spans: &[TokenSpan], needle: &str, role: TokenRole) {
    let start = source.find(needle).unwrap();
    let end = start + needle.len();
    assert!(
        spans.iter().any(|span| span.role() == role
            && span.bytes().start <= start
            && span.bytes().end >= end),
        "missing {role:?} for {needle:?}: {spans:?}"
    );
}

#[test]
fn every_tree_sitter_language_has_a_grammar_whose_query_compiles() {
    assert_eq!(LANGUAGES, TREE_SITTER_LANGUAGES);
    let failed: Vec<_> = LANGUAGES.iter().filter(|id| LOOKUP(id).is_none()).collect();
    assert!(failed.is_empty(), "incompatible queries: {failed:?}");
}

#[test]
fn bundled_queries_respect_predicates() {
    install();
    let registry = Registry::default();
    for (path, source, expected, rejected) in [
        (
            "CMakeLists.txt",
            "set(my_var value FOO)\n",
            ("FOO", TokenRole::Constant),
            ("value", TokenRole::Constant),
        ),
        (
            "main.odin",
            "package main\nCOUNT :: 1\nmain :: proc() { name := COUNT }\n",
            ("COUNT", TokenRole::Constant),
            ("name", TokenRole::Constant),
        ),
        (
            "struct.mm",
            "struct Example { int member; }; int local = 1;\n",
            ("member", TokenRole::Property),
            ("local", TokenRole::Property),
        ),
        (
            "build.groovy",
            "def local = 1\n",
            ("local", TokenRole::Variable),
            ("local", TokenRole::Parameter),
        ),
    ] {
        let input = snapshot(source);
        let spans = SyntaxState::default()
            .tokens(
                &input,
                &registry.resolve(path),
                &[],
                0..input.rope().len_bytes(),
                &SyntaxCancellation::default(),
            )
            .unwrap();
        has_role(source, &spans, expected.0, expected.1);
        let start = source.find(rejected.0).unwrap();
        let end = start + rejected.0.len();
        assert!(
            !spans.iter().any(|span| span.role() == rejected.1
                && span.bytes().start < end
                && start < span.bytes().end),
            "{path}: unexpected {:?} for {:?}: {spans:?}",
            rejected.1,
            rejected.0
        );
    }
}
