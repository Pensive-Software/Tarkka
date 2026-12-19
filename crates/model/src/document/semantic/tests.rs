use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    DiagnosticSeverity, FileKey, InlayHintKind, TokenRole,
    fixtures::{
        self, FAKE_JAVA_SERVERS, FAKE_SERVER, FakeLanguageServers, LANGUAGE_SAMPLE, SYNTAX_SAMPLE,
        TARKKA_ROOT,
    },
};

async fn open(source: Source, path: &str, cx: &mut TestAppContext) -> Entity<Document> {
    crate::install_test_grammars();
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    projects.update(cx, |projects, cx| {
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx)
    });
    let key = FileKey {
        source,
        path: path.into(),
    };
    let document = projects
        .update(cx, |projects, cx| {
            projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
        })
        .await
        .document()
        .unwrap()
        .clone();
    cx.run_until_parked();
    document
}

fn text(document: &Document) -> String {
    document.text().to_string()
}

#[gpui::test]
async fn only_an_uncommitted_file_in_a_servers_language_is_analyzed(cx: &mut TestAppContext) {
    let rust = open(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
    let java = open(Source::Uncommitted, SYNTAX_SAMPLE, cx).await;
    let commit = open(Source::Commit("5e35ea9".into()), SYNTAX_SAMPLE, cx).await;
    rust.read_with(cx, |document, _| {
        assert_eq!(document.language_server(), Some(FAKE_SERVER));
        let severities: Vec<_> = document
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.severity)
            .collect();
        assert_eq!(
            severities,
            [DiagnosticSeverity::Warning, DiagnosticSeverity::Error]
        );
    });
    java.read_with(cx, |document, _| {
        // A group's first server analyzes it until a project chooses another.
        assert_eq!(document.language_server(), Some(FAKE_JAVA_SERVERS[0]));
    });
    commit.read_with(cx, |document, _| {
        assert_eq!(document.language_server(), None);
        assert!(document.diagnostics().is_empty());
    });
}

#[gpui::test]
async fn diagnostics_hints_and_colors_follow_typing_until_the_server_answers(
    cx: &mut TestAppContext,
) {
    let document = open(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
    let viewport = SyntaxViewport::default();
    let (unresolved, binding) = document.update(cx, |document, cx| {
        let len = document.text().len_bytes();
        assert!(document.language_server_needed(&viewport, &(0..len)));
        document.request_viewport_analysis(&viewport, 0..len, cx);
        let text = text(document);
        (text.find("nme").unwrap(), text.find("greeting =").unwrap())
    });
    cx.run_until_parked();
    let (len, before, colors) = document.read_with(cx, |document, _| {
        // With no tree-sitter spans asked for, the server's colors show alone.
        let colors = document.syntax_spans(&viewport, DocumentSide::New).to_vec();
        let greeting = binding..binding + "greeting".len();
        assert!(
            colors
                .iter()
                .any(|span| span.bytes() == greeting && span.role() == TokenRole::Variable)
        );
        let hints = document.inlay_hints(&viewport);
        let hint = hints
            .iter()
            .find(|hint| hint.kind == InlayHintKind::Type)
            .unwrap();
        assert_eq!(hint.offset, binding + "greeting".len());
        assert_eq!(hint.label, ": String");
        assert!(!document.language_server_needed(&viewport, &(0..10)));
        (document.text().len_bytes(), hints.to_vec(), colors)
    });

    document.update(cx, |document, cx| {
        // Ask again, then type at the start before the answer lands. The answer is for the
        // text before the typing, and follows it.
        document.edit(0..0, "// ", cx);
        document.request_viewport_analysis(&viewport, 0..len + 3, cx);
        document.edit(0..0, "é", cx);
        let error = document.diagnostics().last().unwrap();
        assert_eq!(error.range, unresolved + 5..unresolved + 8);
        assert_eq!(&text(document)[error.range.clone()], "nme");
    });
    cx.run_until_parked();
    document.read_with(cx, |document, _| {
        // Both edits came before every hint: three bytes of `// ` and two of `é`.
        let moved: Vec<_> = before
            .iter()
            .map(|hint| InlayHint {
                offset: hint.offset + 5,
                ..hint.clone()
            })
            .collect();
        assert_eq!(document.inlay_hints(&viewport), moved);
        let moved: Vec<_> = colors
            .iter()
            .map(|span| {
                let bytes = span.bytes().start + 5..span.bytes().end + 5;
                (bytes, span.role())
            })
            .collect();
        let shown: Vec<_> = document
            .syntax_spans(&viewport, DocumentSide::New)
            .iter()
            .map(|span| (span.bytes(), span.role()))
            .collect();
        assert_eq!(shown, moved);
        // The answer was for the text before `é`, so they're asked for again.
        assert!(document.language_server_needed(&viewport, &(0..10)));
        let error = document.diagnostics().last().unwrap();
        assert_eq!(&text(document)[error.range.clone()], "nme");
    });
}

#[gpui::test]
async fn server_colors_win_over_tree_sitters_until_a_refresh_brings_new_ones(
    cx: &mut TestAppContext,
) {
    let document = open(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
    let viewport = SyntaxViewport::default();
    let len = document.update(cx, |document, cx| {
        let len = document.text().len_bytes();
        let whole = 0..len;
        document
            .request_viewport_syntax(&viewport, DocumentSide::New, vec![whole], cx)
            .unwrap();
        document.request_viewport_analysis(&viewport, 0..len, cx);
        len
    });
    cx.run_until_parked();
    document.update(cx, |document, cx| {
        let text = text(document);
        let role_at = |document: &Document, side, at| {
            let spans = document.syntax_spans(&viewport, side);
            let span = spans.iter().find(|span| span.bytes().contains(&at));
            span.map(TokenSpan::role)
        };
        // The parameter inside the format string, which tree-sitter colors as the string.
        let inside = text.find("{name}").unwrap() + 1;
        assert_eq!(
            role_at(document, DocumentSide::New, inside),
            Some(TokenRole::Parameter)
        );
        assert_eq!(
            role_at(document, DocumentSide::New, inside - 1),
            Some(TokenRole::String)
        );
        let keyword = text.find("fn greet").unwrap();
        assert_eq!(
            role_at(document, DocumentSide::New, keyword),
            Some(TokenRole::Keyword)
        );

        document.language_server_event(FileEvent::Refresh, cx);
        assert!(document.language_server_needed(&viewport, &(0..len)));
        // What's shown stays until the new answer.
        assert_eq!(
            role_at(document, DocumentSide::New, inside),
            Some(TokenRole::Parameter)
        );
    });
}

#[gpui::test]
async fn a_hover_is_dropped_when_the_text_changes_first(cx: &mut TestAppContext) {
    let document = open(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
    let call = document.read_with(cx, |document, _| text(document).rfind("greet(").unwrap());
    let hover = document.update(cx, |document, cx| document.hover(call + 1, cx));
    let hover = hover.await.unwrap();
    assert!(
        hover
            .markdown
            .starts_with("```rust\npub fn greet(name: &str) -> String\n```")
    );
    assert!(
        hover
            .markdown
            .ends_with("Greets `name`, shortened to fit the limit.")
    );
    let stale = document.update(cx, |document, cx| {
        let stale = document.hover(call + 1, cx);
        document.edit(0..0, " ", cx);
        stale
    });
    assert_eq!(stale.await, None);
}

#[gpui::test]
async fn a_deleted_file_leaves_its_server(cx: &mut TestAppContext) {
    let document = open(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
    document.update(cx, |document, cx| {
        let mut versions = crate::FileVersions {
            old: crate::Version::Text(text(document)),
            new: crate::Version::Missing,
            old_source: document.base_file.source.clone(),
            new_source: document.new_file.source.clone(),
        };
        versions.new_source.path = LANGUAGE_SAMPLE.into();
        let stamp = document.start_refresh();
        document.refresh(stamp, versions, cx);
        assert_eq!(document.language_server(), None);
        assert!(document.diagnostics().is_empty());
    });
}
