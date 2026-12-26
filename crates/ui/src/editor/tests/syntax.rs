use std::sync::Arc;

use gpui::{AppContext as _, TestAppContext, VisualTestContext};
use model::{
    DocumentSide, FileKey, Projects, Source, TokenRole,
    fixtures::{FakeGit, SYNTAX_SAMPLE, TARKKA_ROOT},
};

use super::*;

fn token_at(
    document: &Document,
    viewport: &SyntaxViewport,
    side: DocumentSide,
    byte: usize,
) -> Option<TokenRole> {
    document
        .syntax_spans(viewport, side)
        .iter()
        .find(|span| span.bytes().contains(&byte))
        .map(model::TokenSpan::role)
}

#[gpui::test]
async fn syntax_follows_real_viewports_sides_and_edits(cx: &mut TestAppContext) {
    let (editor, _, ref mut cx) = editor_on(Source::Uncommitted, SYNTAX_SAMPLE, cx).await;
    let (document, viewport) = editor.read_with(cx, |editor, _| {
        (
            editor.document().unwrap().clone(),
            editor.syntax_viewport.clone(),
        )
    });
    let visible_token_at =
        |document: &Document, side, byte| token_at(document, &viewport, side, byte);
    document.read_with(cx, |document, _| {
        let base = document.base_snapshot().rope().to_string();
        let new = document.text().to_string();
        assert_eq!(
            visible_token_at(document, DocumentSide::Base, base.find("404").unwrap()),
            Some(TokenRole::Number)
        );
        assert_eq!(
            visible_token_at(document, DocumentSide::New, new.find("café").unwrap()),
            Some(TokenRole::String)
        );
        assert_eq!(
            visible_token_at(document, DocumentSide::Base, base.find("old").unwrap()),
            Some(TokenRole::String)
        );
        assert_eq!(
            visible_token_at(document, DocumentSide::New, new.find("24").unwrap()),
            Some(TokenRole::Number)
        );
        assert_eq!(
            visible_token_at(
                document,
                DocumentSide::New,
                document.text().line_to_byte(55) + 7
            ),
            None
        );
    });

    editor.update_in(cx, |editor, _, cx| editor.reveal(54..58, cx));
    cx.run_until_parked_with_frame();
    document.read_with(cx, |document, _| {
        assert_eq!(
            visible_token_at(
                document,
                DocumentSide::New,
                document.text().line_to_byte(55) + 7
            ),
            Some(TokenRole::Comment)
        );
    });

    editor.update_in(cx, |editor, _, cx| editor.set_mode(Mode::Plain, cx));
    let scroll_to = |cx: &mut VisualTestContext, line| {
        editor.update_in(cx, |editor, _, cx| {
            editor.list.scroll_to(gpui::ListOffset {
                item_ix: line,
                offset_in_item: Pixels::ZERO,
            });
            cx.notify();
        });
    };
    scroll_to(cx, 55);
    let edit = document.read_with(cx, |document, _| document.text().line_to_byte(66));
    document.update(cx, |document, cx| {
        document.edit(
            edit..edit,
            "     */\r\n    private static int live = 7;\r\n    /*\r\n",
            cx,
        );
        // The colors stay while the edited text is parsed again.
        assert!(
            !document
                .syntax_spans(&viewport, DocumentSide::New)
                .is_empty()
        );
    });
    scroll_to(cx, 66);
    cx.run_until_parked_with_frame();
    document.read_with(cx, |document, _| {
        let text = document.text().to_string();
        assert!(
            document
                .syntax_spans(&viewport, DocumentSide::Base)
                .is_empty()
        );
        assert_eq!(
            visible_token_at(document, DocumentSide::New, text.find("static").unwrap()),
            Some(TokenRole::Keyword)
        );
        assert_eq!(
            visible_token_at(document, DocumentSide::New, text.find("café").unwrap()),
            None
        );
    });

    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| Projects::new(git));
    let key = FileKey {
        source: Source::Commit("5e35ea9".into()),
        path: SYNTAX_SAMPLE.into(),
    };
    let commit = projects
        .update(cx, |projects, cx| {
            projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
        })
        .await
        .document()
        .unwrap()
        .clone();
    scroll_to(cx, 110);
    editor.update_in(cx, |editor, _, cx| {
        editor.set_mode(Mode::Changes, cx);
        editor.set_document(Some(commit.clone()), cx);
    });
    cx.run_until_parked_with_frame();
    let commit_viewport = editor.read_with(cx, |editor, _| editor.syntax_viewport.clone());
    document.read_with(cx, |document, _| {
        assert!(
            document
                .syntax_spans(&viewport, DocumentSide::New)
                .is_empty()
        );
    });
    commit.read_with(cx, |document, _| {
        let base = document.base_snapshot().rope().to_string();
        assert!(!document.is_editable());
        assert_eq!(
            token_at(
                document,
                &commit_viewport,
                DocumentSide::Base,
                base.find("404").unwrap()
            ),
            Some(TokenRole::Number)
        );
        assert!(!document.text().to_string().contains("static int live"));
    });
}
