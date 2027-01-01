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
    fn change(&mut self, _: calls::Change) -> Result<(), String> {
        Ok(())
    }
    fn saved(&mut self, _: calls::Saved) {}
    fn close(&mut self, _: calls::Close) {}
    fn hover(&mut self, call: calls::Hover) -> Result<Option<Hover>, String> {
        Ok(Some(Hover {
            span: None,
            markdown: call.offset.to_string(),
        }))
    }
    fn definition(&mut self, call: calls::Definition) -> Result<Option<Location>, String> {
        Ok((call.offset > 0).then(|| Location::supplied(library(), 7)))
    }
    fn inlay_hints(&mut self, _: calls::InlayHints) -> Result<Vec<InlayHint>, String> {
        Ok(Vec::new())
    }
    fn semantic_tokens(&mut self, _: calls::SemanticTokens) -> Result<Vec<Token>, String> {
        Ok(Vec::new())
    }
    fn completions(&mut self, call: calls::Completions) -> Result<Vec<Completion>, String> {
        let typed = Span::new(call.offset as usize - 2, call.offset as usize);
        Ok(vec![
            Completion::new("toString()", CompletionKind::Method, typed)
                .with_detail("String")
                .inserting("toString"),
        ])
    }
    fn references(&mut self, call: calls::References) -> Result<Vec<Reference>, String> {
        let at = |path: &str| Reference::new(path, Span::new(4, 7));
        Ok(if call.declaration {
            vec![at("A.java"), at("B.java")]
        } else {
            vec![at("B.java")]
        })
    }
    fn prepare_rename(&mut self, call: calls::PrepareRename) -> Result<Option<Span>, String> {
        Ok((call.offset > 0).then(|| Span::new(0, 3)))
    }
    fn rename(&mut self, call: calls::Rename) -> Result<Vec<FileEdit>, String> {
        if call.name == "class" {
            return Err("class is a keyword".into());
        }
        Ok(vec![FileEdit::new(
            "A.java",
            vec![Edit::new(Span::new(0, 3), call.name)],
        )])
    }
    fn supplied_text(&mut self, call: calls::SuppliedText) -> Result<String, String> {
        Ok(format!("the text of {}", call.id))
    }
    fn act_on_title_bar_item(&mut self, _: calls::ActOnTitleBarItem) {}
    fn code_lenses(&mut self, call: calls::CodeLenses) -> Result<Vec<CodeLens>, String> {
        let offset = call.span.start as usize;
        Ok(vec![
            CodeLens::new(offset, "2 usages").with_action(LensAction::references(offset)),
            CodeLens::new(offset, "Overrides")
                .with_action(LensAction::GoTo(Location::new("Base.java", 9))),
        ])
    }
}

fn library() -> Supplied {
    Supplied {
        id: "jdk-21/java.lang.String".into(),
        name: "String.java".into(),
        from: "java.base, JDK 21".into(),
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
            value: Chosen::Jdk(ChosenJdk::Named("jdk-21".into())),
        }],
        threads: 16,
        folders: vec![LentFolder {
            kind: "jdks".into(),
            guest: "/jdks/jdk-21".into(),
        }],
        folders_off: vec!["maven-repository".into()],
        permissions: vec![AskedPermission {
            kind: permission_kind::NETWORK.into(),
            withheld: Some("Not trusted.".into()),
        }],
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

#[test]
fn the_editor_s_calls_cross_with_what_they_say() {
    let document = DocumentId(1);
    let [completion] = round_trip(calls::Completions {
        document,
        offset: 10,
    })
    .unwrap()
    .try_into()
    .unwrap();
    assert_eq!(completion.label, "toString()");
    assert_eq!(completion.edit.text, "toString");
    assert_eq!(completion.edit.span.range(), 8..10);
    assert_eq!(completion.detail.as_deref(), Some("String"));
    let references = |declaration| {
        round_trip(calls::References {
            document,
            offset: 5,
            declaration,
        })
        .unwrap()
        .len()
    };
    assert_eq!((references(true), references(false)), (2, 1));
    let prepare = |offset| round_trip(calls::PrepareRename { document, offset }).unwrap();
    assert_eq!((prepare(0), prepare(1)), (None, Some(Span::new(0, 3))));
    let rename = |name: &str| {
        round_trip(calls::Rename {
            document,
            offset: 1,
            name: name.into(),
        })
    };
    assert_eq!(rename("Bar").unwrap()[0].edits[0].text, "Bar");
    assert_eq!(rename("class"), Err("class is a keyword".into()));
    let lenses = round_trip(calls::CodeLenses {
        document,
        span: Span::new(40, 60),
    })
    .unwrap();
    assert_eq!(
        lenses.iter().map(|lens| &lens.action).collect::<Vec<_>>(),
        [
            &Some(LensAction::References { offset: 40 }),
            &Some(LensAction::GoTo(Location::new("Base.java", 9))),
        ]
    );
}

#[test]
fn a_file_the_server_supplies_crosses_as_it_named_it() {
    let definition = |offset| {
        round_trip(calls::Definition {
            document: DocumentId(1),
            offset,
        })
        .unwrap()
    };
    assert_eq!(definition(0), None);
    let found = definition(1).unwrap();
    assert_eq!(found.file, FileRef::Supplied(library()));
    assert_eq!(found.offset, 7);
    let text = round_trip(calls::SuppliedText {
        server: ServerId(1),
        id: library().id,
    });
    assert_eq!(text.unwrap(), "the text of jdk-21/java.lang.String");
}

#[test]
fn a_list_of_edits_is_applied_as_each_was_made_on_the_text_before_them() {
    let edits = [
        Edit::new(Span::new(0, 1), "That"),
        Edit::new(Span::new(5, 5), "really "),
        Edit::new(Span::new(7, 10), "car"),
    ];
    let mut text = "A is a cat".to_owned();
    Edit::apply_all(&edits, &mut text).unwrap();
    assert_eq!(text, "That is really a car");
    for wrong in [
        // Out of order.
        vec![
            Edit::new(Span::new(5, 6), "x"),
            Edit::new(Span::new(0, 1), "y"),
        ],
        // Overlapping.
        vec![
            Edit::new(Span::new(0, 3), "x"),
            Edit::new(Span::new(2, 4), "y"),
        ],
        // Past the end.
        vec![Edit::new(Span::new(9, 20), "x")],
    ] {
        let mut text = "A is a cat".to_owned();
        assert!(Edit::apply_all(&wrong, &mut text).is_err(), "{wrong:?}");
        assert_eq!(text, "A is a cat");
    }
}

#[test]
fn a_completions_edits_are_one_list_in_order() {
    let completion = Completion {
        more_edits: vec![
            Edit::new(Span::new(0, 0), "use a::B;\n"),
            Edit::new(Span::new(30, 30), ")"),
        ],
        ..Completion::new("B::new(", CompletionKind::Function, Span::new(20, 21))
    };
    let starts: Vec<_> = (completion.edits().iter())
        .map(|edit| edit.span.start)
        .collect();
    assert_eq!(starts, [0, 20, 30]);
}

#[test]
fn an_import_added_where_a_completion_replaces_goes_before_it() {
    let completion = Completion {
        more_edits: vec![Edit::new(Span::new(0, 0), "import java.util.List;\n")],
        ..Completion::new("List", CompletionKind::Class, Span::new(0, 3))
    };
    let edits = completion.edits();
    assert_eq!(edits[0].span, Span::new(0, 0));
    let mut text = "Lis x;".to_owned();
    Edit::apply_all(&edits, &mut text).unwrap();
    assert_eq!(text, "import java.util.List;\nList x;");
}

#[cfg(feature = "guest")]
#[test]
fn nothing_in_a_quoted_text_ends_its_block_of_code() {
    assert_eq!(guest::code_block("[ERROR] a\n"), "\n```\n[ERROR] a\n```\n");
    assert_eq!(
        guest::code_block("a\n````\n[b](https://a.example) `c`"),
        "\n`````\na\n````\n[b](https://a.example) `c`\n`````\n"
    );
}
