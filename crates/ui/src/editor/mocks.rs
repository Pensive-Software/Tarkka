use std::{path::Path, sync::Arc};

use components::Answer;
use gpui::{
    AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window,
    div,
};
use mock::Mock;
use model::{
    ConflictSide, FileKey, Projects, Source,
    fixtures::{
        self, CONFLICTED_SAMPLE, FakeLanguageServers, HARBOR_ROOT, LANGUAGE_SAMPLE, SYNTAX_SAMPLE,
        TARKKA_ROOT,
    },
};
use settings::Scope;
use theme::{ActiveTheme, DensityPreset, Theme, dp};

use super::{
    CONFLICT_LAYOUT, ConflictLayout, Editor, Mode,
    hover::word_at,
    keys::{FindPrevious, OpenFind},
    pane_render::{EMPTY_RESULT, EmptyResult},
    wrap::{SOFT_WRAP, WRAP_GUTTER, WRAP_INDENT, WrapGutter, WrapIndent},
};

impl Editor {
    /// Types `text` at `offset`, as clicking there and typing would.
    pub fn type_at(&mut self, offset: usize, text: &str, cx: &mut Context<Self>) {
        self.insert(Some(offset..offset), text, cx);
    }

    /// Opens the find field on `query`, as typing it there does.
    fn find_text(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(&OpenFind, window, cx);
        if let Some(find) = &self.find {
            let input = find.input.clone();
            input.update(cx, |input, cx| input.set_text(query.to_string(), cx));
        }
        // At once, so a mock can step on from there.
        self.find_typed(cx);
    }

    /// Underlines the word at `offset`, as holding Ctrl with the pointer on it does.
    pub fn show_link(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.link = self.text(cx).map(|text| word_at(text, offset));
        cx.notify();
    }

    /// Settles every conflict by accepting ours and dismissing theirs, as clicking through them
    /// does.
    pub fn settle_conflicts(&mut self, cx: &mut Context<Self>) {
        while let Some(conflict) = self.conflicts.framed_at(0) {
            self.answer(conflict, ConflictSide::Ours, Some(Answer::Accepted), cx);
            self.answer(conflict, ConflictSide::Theirs, Some(Answer::Dismissed), cx);
        }
    }
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        Mock::new("editor", "syntax_changes", |window, cx| {
            editor(Mode::Changes, Source::Uncommitted, window, cx)
        })
        .size(760., 390.),
        Mock::new("editor", "syntax_changes_light", |window, cx| {
            cx.set_global(Theme::tarkka_light());
            editor(Mode::Changes, Source::Uncommitted, window, cx)
        })
        .size(760., 390.),
        Mock::new("editor", "syntax_changes_paper", |window, cx| {
            cx.set_global(Theme::tarkka_paper());
            editor(Mode::Changes, Source::Uncommitted, window, cx)
        })
        .size(760., 390.),
        // Slim enough that the longer lines wrap, with the changed words filled on every row.
        Mock::new("editor", "wrapped", |window, cx| {
            editor(Mode::Changes, Source::Uncommitted, window, cx)
        })
        .size(320., 520.),
        Mock::new("editor", "wrapped_marks_light", |window, cx| {
            cx.set_global(Theme::tarkka_light());
            WRAP_GUTTER.set(WrapGutter::Mark, cx);
            editor(Mode::Changes, Source::Uncommitted, window, cx)
        })
        .size(320., 520.),
        Mock::new("editor", "wrapped_at_column_0_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            WRAP_INDENT.set(WrapIndent::Edge, cx);
            editor(Mode::Changes, Source::Uncommitted, window, cx)
        })
        .size(320., 380.),
        Mock::new("editor", "unwrapped", |window, cx| {
            SOFT_WRAP.set(false, cx);
            editor(Mode::Changes, Source::Uncommitted, window, cx)
        })
        .size(320., 390.),
        Mock::new("editor", "syntax_commit", |window, cx| {
            editor(Mode::File, Source::Commit("5e35ea9".into()), window, cx)
        })
        .size(760., 290.),
        Mock::new("editor", "syntax_plain", |window, cx| {
            editor(Mode::Plain, Source::Uncommitted, window, cx)
        })
        .size(760., 290.),
        // The find field over the code, with the first match from the cursor selected.
        Mock::new("editor", "find", |window, cx| {
            finding("preview", window, cx)
        })
        .size(760., 390.),
        Mock::new("editor", "find_no_matches", |window, cx| {
            finding("previews", window, cx)
        })
        .size(760., 390.),
        // Stepped back to a match in a removed line, above the two in the lines that replaced it.
        Mock::new("editor", "find_removed", |window, cx| {
            finding_back("final", window, cx)
        })
        .size(760., 390.),
        Mock::new("editor", "find_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            finding("preview", window, cx)
        })
        .size(760., 390.),
        // Inferred types and parameter names, an error and a warning, from a language server.
        Mock::new("editor", "language_server", |window, cx| {
            language(Mode::File, None, window, cx)
        })
        .size(760., 620.),
        // The server's colors over tree-sitter's, in a theme that gives parameters their own.
        Mock::new("editor", "language_colors_paper", |window, cx| {
            cx.set_global(Theme::tarkka_paper());
            language(Mode::File, None, window, cx)
        })
        .size(760., 620.),
        Mock::new("editor", "language_hover", |window, cx| {
            language(
                Mode::File,
                Some(Then::Rests("shorten(&greeting)")),
                window,
                cx,
            )
        })
        .size(760., 620.),
        Mock::new("editor", "language_problem_hover", |window, cx| {
            language(Mode::File, Some(Then::Rests("nme)")), window, cx)
        })
        .size(760., 620.),
        // Ctrl held with the pointer on a call, which a click goes to the definition of.
        Mock::new("editor", "language_link", |window, cx| {
            language(
                Mode::File,
                Some(Then::HoldsCtrl("shorten(&greeting)")),
                window,
                cx,
            )
        })
        .size(760., 620.),
        // A conflicted file: each conflict as its two sides, waiting for their answers.
        Mock::new("editor", "conflicts", |window, cx| {
            conflicted(&[], window, cx)
        })
        .size(712., 440.),
        Mock::new("editor", "conflicts_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            conflicted(&[], window, cx)
        })
        .size(712., 360.),
        // One side answered, which waits for the other side's answer.
        Mock::new("editor", "conflict_side_accepted", |window, cx| {
            conflicted(&[(ConflictSide::Ours, Answer::Accepted)], window, cx)
        })
        .size(712., 440.),
        Mock::new("editor", "conflict_side_dismissed", |window, cx| {
            conflicted(&[(ConflictSide::Theirs, Answer::Dismissed)], window, cx)
        })
        .size(712., 440.),
        // Both sides answered, so the first conflict is the side that was accepted.
        Mock::new("editor", "conflict_settled", |window, cx| {
            const ANSWERS: &[(ConflictSide, Answer)] = &[
                (ConflictSide::Ours, Answer::Accepted),
                (ConflictSide::Theirs, Answer::Dismissed),
            ];
            conflicted(ANSWERS, window, cx)
        })
        .size(712., 440.),
        // The same file wide enough for three panes: ours, the result and theirs.
        Mock::new("editor", "panes", |window, cx| panes(&[], window, cx)).size(940., 480.),
        Mock::new("editor", "panes_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            panes(&[], window, cx)
        })
        .size(940., 400.),
        // Too slim for three panes, so the conflicts show inline though the sides are read.
        Mock::new("editor", "panes_too_narrow", |window, cx| {
            panes(&[], window, cx)
        })
        .size(712., 440.),
        // Theirs clicked in, which shows in the result while ours waits for its answer.
        Mock::new("editor", "panes_theirs_accepted", |window, cx| {
            panes(&[(ConflictSide::Theirs, Answer::Accepted)], window, cx)
        })
        .size(940., 480.),
        Mock::new("editor", "panes_ours_dismissed", |window, cx| {
            panes(&[(ConflictSide::Ours, Answer::Dismissed)], window, cx)
        })
        .size(940., 480.),
        // Then ours clicked in too, so the first conflict is both sides, theirs first.
        Mock::new("editor", "panes_settled", |window, cx| {
            panes(THEIRS_THEN_OURS, window, cx)
        })
        .size(940., 480.),
        // The result as tall as the sides, which the setting can keep it at.
        Mock::new("editor", "panes_open", |window, cx| {
            EMPTY_RESULT.set(EmptyResult::Open, cx);
            panes(&[], window, cx)
        })
        .size(940., 480.),
        Mock::new("editor", "panes_open_theirs_accepted", |window, cx| {
            EMPTY_RESULT.set(EmptyResult::Open, cx);
            panes(&[(ConflictSide::Theirs, Answer::Accepted)], window, cx)
        })
        .size(940., 480.),
        Mock::new("editor", "panes_open_settled", |window, cx| {
            EMPTY_RESULT.set(EmptyResult::Open, cx);
            panes(THEIRS_THEN_OURS, window, cx)
        })
        .size(940., 480.),
        // Neither side went in, so the result stays closed.
        Mock::new("editor", "panes_neither", |window, cx| {
            const ANSWERS: &[(ConflictSide, Answer)] = &[
                (ConflictSide::Ours, Answer::Dismissed),
                (ConflictSide::Theirs, Answer::Dismissed),
            ];
            panes(ANSWERS, window, cx)
        })
        .size(940., 480.),
    ]
}

fn editor(mode: Mode, source: Source, window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        mode,
        source,
        |_, _, _, _| {},
        window,
        cx,
    )
}

const THEIRS_THEN_OURS: &[(ConflictSide, Answer)] = &[
    (ConflictSide::Theirs, Answer::Accepted),
    (ConflictSide::Ours, Answer::Accepted),
];

/// The sample file a merge left two conflicts in, inline, after the first one's sides got
/// `answers`.
fn conflicted(
    answers: &'static [(ConflictSide, Answer)],
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let editor = panes(answers, window, cx);
    CONFLICT_LAYOUT.set(ConflictLayout::Inline, cx);
    editor
}

/// [`conflicted`], in three panes.
fn panes(answers: &'static [(ConflictSide, Answer)], window: &mut Window, cx: &mut App) -> AnyView {
    open(
        HARBOR_ROOT,
        CONFLICTED_SAMPLE,
        Mode::File,
        Source::Uncommitted,
        move |editor, projects, _, cx| {
            editor.set_conflicted(true, cx);
            let (root, path) = (Path::new(HARBOR_ROOT), Path::new(CONFLICTED_SAMPLE));
            let read = projects.update(cx, |projects, cx| {
                projects.open_conflict_sides(root, path, cx)
            });
            // The read finishes only while the projects are still there.
            let projects = projects.clone();
            cx.spawn(async move |editor, cx| {
                let sides = read.await.expect("the sample is conflicted");
                drop(projects);
                editor.update(cx, |editor, cx| {
                    editor.set_conflict_sides(sides, cx);
                    for &(side, answer) in answers {
                        editor.answer(0, side, Some(answer), cx);
                    }
                    // A mock is the state at rest, after an accepted side's lines have landed.
                    editor.panes.stop_sliding();
                })
            })
            .detach();
        },
        window,
        cx,
    )
}

/// The syntax sample's changes, with the find field open on `query`.
fn finding(query: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        Mode::Changes,
        Source::Uncommitted,
        move |editor, _, window, cx| Then::Finds(query).happen(editor, window, cx),
        window,
        cx,
    )
}

/// [`finding`], then a step back from the match the query selected.
fn finding_back(query: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        Mode::Changes,
        Source::Uncommitted,
        move |editor, _, window, cx| {
            Then::Finds(query).happen(editor, window, cx);
            editor.find_previous(&FindPrevious, window, cx);
        },
        window,
        cx,
    )
}

/// What happens once the sample is open: the pointer rests on the first occurrence of some
/// text, or holds Ctrl there, or the find field opens on a query.
#[derive(Clone, Copy)]
enum Then {
    Rests(&'static str),
    HoldsCtrl(&'static str),
    Finds(&'static str),
}

impl Then {
    fn happen(self, editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) {
        let offset = |on: &str, cx: &App| {
            let text = editor.text(cx).expect("the sample is open").to_string();
            text.find(on).expect("the sample has the text")
        };
        match self {
            Then::Rests(on) => {
                // About where the text is, past the line numbers.
                let x = dp(300.).to_pixels(window.rem_size());
                editor.hover(offset(on, cx), x, cx);
            }
            Then::HoldsCtrl(on) => editor.show_link(offset(on, cx), cx),
            Then::Finds(query) => editor.find_text(query, window, cx),
        }
    }
}

/// The Rust sample, analyzed by the fake language server, and what happens `then`.
fn language(mode: Mode, then: Option<Then>, window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        LANGUAGE_SAMPLE,
        mode,
        Source::Uncommitted,
        move |editor, _, window, cx| {
            if let Some(then) = then {
                then.happen(editor, window, cx);
            }
        },
        window,
        cx,
    )
}

/// An editor in `mode` on the sample file at `path` in the repository at `root`. Once the file
/// is open, `then` puts the editor in the state to show.
fn open(
    root: &'static str,
    path: &str,
    mode: Mode,
    source: Source,
    then: impl FnOnce(&mut Editor, &Entity<Projects>, &mut Window, &mut Context<Editor>) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    crate::declare_settings(cx);
    let projects = cx.new(|cx| {
        let mut projects = fixtures::trusting(Arc::default());
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx);
        projects
    });
    let key = FileKey {
        source,
        path: path.into(),
    };
    let open = projects.update(cx, |projects, cx| {
        projects.open_document(root.into(), key.clone(), cx)
    });
    let editor = cx.new(|cx| {
        cx.spawn_in(window, async move |editor, cx| {
            let document = open.await.document().cloned();
            assert!(document.is_some(), "the sample opens");
            editor
                .update_in(cx, |editor: &mut Editor, window, cx| {
                    editor.set_mode(mode, cx);
                    editor.set_document(document, cx);
                    then(editor, &projects, window, cx);
                })
                .ok();
        })
        .detach();
        Editor::new(Scope::Everywhere, window, cx)
    });
    cx.new(|_| Frame(editor)).into()
}

struct Frame(Entity<Editor>);

impl Render for Frame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().colors.surface_app)
            .child(self.0.clone())
    }
}
