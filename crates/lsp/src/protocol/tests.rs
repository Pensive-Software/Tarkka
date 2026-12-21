use super::*;

#[test]
fn positions_count_utf16_and_clamp_to_the_line_as_the_protocol_says() {
    let rope = Rope::from_str("🦀 a\r\né\nlast");
    let at =
        |line: u64, character: u64| offset(&rope, &json!({"line": line, "character": character}));
    assert_eq!(at(0, 0), Some(0));
    // The crab is two UTF-16 units and four bytes.
    assert_eq!(at(0, 2), Some(4));
    assert_eq!(at(0, 1), None, "inside a surrogate pair");
    // Past the end of a CRLF line is its end, before the CR.
    assert_eq!(at(0, 99), Some(6));
    assert_eq!(at(1, 1), Some(10));
    assert_eq!(at(2, 4), Some(15));
    assert_eq!(at(9, 0), Some(rope.len_bytes()));
    for offset in [0, 4, 6, 8, 10, 11, 15] {
        let position = position(&rope, offset).unwrap();
        assert_eq!(self::offset(&rope, &position), Some(offset), "{position}");
    }
    assert_eq!(position(&rope, 1), None);
}

#[test]
fn diagnostics_hover_and_hints_convert_from_each_shape() {
    let rope = Rope::from_str("let value = load();\n");
    let range = json!({"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 9}});
    let found = diagnostics(
        &rope,
        &json!([
            {"range": range, "severity": 2, "message": "unused", "source": "rustc"},
            {"range": range, "message": "no severity"},
            {"range": {"start": {"line": 0, "character": 9}, "end": {"line": 0, "character": 4}}, "message": "reversed"},
        ]),
    );
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].range, 4..9);
    assert_eq!(found[0].severity, DiagnosticSeverity::Warning);
    assert_eq!(found[0].source.as_deref(), Some("rustc"));
    assert_eq!(found[1].severity, DiagnosticSeverity::Error);

    let hover = hover(
        &rope,
        &json!({"contents": [{"language": "rust", "value": "let value: u8"}, "Loaded."], "range": range}),
    )
    .unwrap();
    assert_eq!(hover.markdown, "```rust\nlet value: u8\n```\n\nLoaded.");
    assert_eq!(hover.range, Some(4..9));
    assert_eq!(super::hover(&rope, &json!({"contents": ""})), None);
    assert_eq!(super::hover(&rope, &Value::Null), None);

    let long = ": Promise<Map<string, Array<User>>>";
    let hints = inlay_hints(
        &rope,
        &json!([
            {"position": {"line": 0, "character": 17}, "label": "id:", "kind": 2, "paddingRight": true},
            {"position": {"line": 0, "character": 9}, "label": [{"value": ": "}, {"value": &long[2..]}], "kind": 1, "paddingLeft": true},
            {"position": {"line": 0, "character": 9}, "label": ""},
        ]),
    );
    assert_eq!(hints.len(), 2);
    assert_eq!(hints[0].offset, 9);
    assert_eq!(hints[0].label, ": Promise<…>");
    assert_eq!(hints[0].tooltip.as_deref(), Some(long));
    assert_eq!(hints[1].label, "id: ");
    assert_eq!(hints[1].kind, InlayHintKind::Parameter);
    assert_eq!(hints[1].tooltip, None);
}

#[test]
fn tokens_count_utf16_from_the_token_before_and_keep_to_the_lines_asked_for() {
    let text = TextSnapshot::new(
        text::SourceStamp {
            source: text::SourceId::default(),
            revision: 0,
        },
        &Rope::from_str("let 🦀x = 1;\nfn go() { go() }\nlast\n"),
    );
    let legend = json!({"tokenTypes": ["variable", "function"], "tokenModifiers": ["declaration"]});
    let result = json!({"data": [
        // Inside the crab's surrogate pair.
        0, 5, 1, 0, 0,
        0, 1, 1, 0, 1,
        // Over the token before.
        0, 0, 1, 0, 0,
        1, 3, 2, 1, 1,
        0, 7, 2, 1, 0,
        // A type the legend doesn't have.
        0, 4, 1, 9, 0,
        // Past the end of its line.
        1, 0, 9, 0, 0,
    ]});
    let words = |range: Range<usize>| -> Vec<_> {
        let source = text.rope().to_string();
        semantic_tokens(&text, &legend, &result, &range)
            .into_iter()
            .map(|span| (source[span.bytes()].to_owned(), span.role()))
            .collect()
    };
    let all = words(0..text.rope().len_bytes());
    assert_eq!(
        all,
        [
            ("x".to_owned(), TokenRole::Variable),
            ("go".to_owned(), TokenRole::Function),
            ("go".to_owned(), TokenRole::FunctionCall),
        ]
    );
    let second_line = "let 🦀x = 1;\n".len();
    assert_eq!(words(second_line..second_line), all[1..]);
}

#[test]
fn every_type_listed_for_a_server_and_rust_analyzers_own_for_constants_have_roles() {
    for kind in TOKEN_TYPES {
        assert!(token_role(kind, |_| false).is_some(), "{kind}");
    }
    for kind in ["const", "static"] {
        assert_eq!(
            token_role(kind, |_| false),
            Some(TokenRole::Constant),
            "{kind}"
        );
    }
}

#[test]
fn simple_types_stay_readable_and_complex_ones_keep_their_outer_shape() {
    for text in [": number", ": Promise<User | null>", ": { id: string }"] {
        assert_eq!(compact_label(text), text);
    }
    assert_eq!(
        compact_label(": Promise<{ text: '>'; callback: () => { id: string } }>"),
        ": Promise<…>"
    );
    assert_eq!(compact_label(": {\n id: string;\n}"), ": {…}");
    // An arrow closes nothing, and a lifetime opens no quote.
    assert_eq!(
        compact_label(": Arc<dyn Fn(Request) -> Result<Response, Error> + Send + Sync>"),
        ": Arc<…>"
    );
    assert_eq!(
        compact_label(": HashMap<&'static str, Vec<Box<dyn Fn() + Send + 'static>>>"),
        ": HashMap<…>"
    );
    // Quotes still hide their brackets, and one left open is read as text.
    assert_eq!(
        compact_label(": Record<\"a>\", Map<string, Set<number>>>"),
        ": Record<…>"
    );
    assert_eq!(
        compact_label(": Wrapper<\"open, Map<K, Set<V>>>"),
        ": Wrapper<…>"
    );
    let long = format!(": {}", "変数".repeat(50));
    assert_eq!(compact_label(&long).chars().count(), MAX_LABEL_CHARS);
    assert!(compact_label(&long).ends_with('…'));
}
