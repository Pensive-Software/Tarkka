use super::*;

struct Echo;

impl calls::Handler for Echo {
    fn start(&mut self, call: calls::Start) -> Result<ServerId, String> {
        Err(call.id)
    }
    fn files_changed(&mut self, _: calls::FilesChanged) {}
    fn open(&mut self, _: calls::Open) -> Result<DocumentId, String> {
        Ok(DocumentId(7))
    }
    fn work(&mut self, _: calls::Work) -> bool {
        true
    }
    fn change(&mut self, _: calls::Change) {}
    fn saved(&mut self, _: calls::Saved) {}
    fn close(&mut self, _: calls::Close) {}
    fn hover(&mut self, call: calls::Hover) -> Result<Option<Hover>, String> {
        Ok(Some(Hover {
            span: None,
            markdown: call.offset.to_string(),
        }))
    }
    fn definition(&mut self, _: calls::Definition) -> Result<Option<Location>, String> {
        Ok(None)
    }
    fn inlay_hints(&mut self, _: calls::InlayHints) -> Result<Vec<InlayHint>, String> {
        Ok(Vec::new())
    }
    fn semantic_tokens(&mut self, _: calls::SemanticTokens) -> Result<Vec<Token>, String> {
        Ok(Vec::new())
    }
}

/// Sends `call` through its encoding to [`Echo`], as Tarkka and a plugin would.
fn round_trip<C: Call + Into<calls::Request>>(call: C) -> C::Reply {
    let request: calls::Request = decode(&encode(&call.into())).unwrap();
    decode(&request.answer(&mut Echo)).unwrap()
}

#[test]
fn a_call_is_answered_with_its_own_reply() {
    let started = round_trip(calls::Start {
        id: "java".into(),
        options: vec![OptionValue {
            key: "jdk".into(),
            value: "21".into(),
        }],
        threads: 16,
        folders: vec!["/jdks/jdk-21".into()],
    });
    assert_eq!(started, Err("java".into()));
    let hover = round_trip(calls::Hover {
        document: DocumentId(7),
        offset: 42,
    });
    assert_eq!(hover.unwrap().unwrap().markdown, "42");
    assert!(round_trip(calls::Work {
        server: ServerId(1)
    }));
}

#[test]
fn a_reply_with_nothing_to_say_is_no_bytes() {
    assert!(encode(&()).is_empty());
    decode::<()>(&[]).unwrap();
}

#[test]
fn bytes_past_the_value_are_refused() {
    let mut bytes = encode(&calls::Request::from(calls::Saved {
        document: DocumentId(1),
    }));
    bytes.push(0);
    assert!(matches!(
        decode::<calls::Request>(&bytes),
        Err(DecodeError::Trailing(1))
    ));
}

#[test]
fn spans_convert_and_compare() {
    let span = Span::from(2..5);
    assert_eq!(span.range(), 2..5);
    assert_eq!(span.len(), 3);
    assert!(span.touches(5) && !span.touches(6));
    assert!(span.overlaps(Span::new(4, 9)));
    assert!(!span.overlaps(Span::new(5, 9)));
    assert!(span.overlaps(Span::at(3)));
    assert!(Span::at(7).is_empty());
    assert_eq!(Span::at(usize::MAX).start, u32::MAX);
}

#[test]
fn constructors_fill_the_optional_fields() {
    let diagnostic = Diagnostic::warning(Span::new(0, 1), "unused").with_source("javac");
    assert_eq!(diagnostic.severity, Severity::Warning);
    assert_eq!(diagnostic.source.as_deref(), Some("javac"));
    let hint = InlayHint::parameter(4, "name: ").with_tooltip("String name");
    assert_eq!((hint.offset, hint.kind), (4, InlayHintKind::Parameter));
    assert_eq!(
        Hover::new("x").with_span(Span::at(1)).span,
        Some(Span::at(1))
    );
}

#[test]
fn where_a_reply_is_packs_into_one_number() {
    assert_eq!(abi::unpack(abi::pack(0xdead_beef, 12)), (0xdead_beef, 12));
}
