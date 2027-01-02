use std::{path::Path, sync::Arc, time::Duration};

use components::Answer;
use gpui::{
    AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window,
    div, point,
};
use mock::Mock;
use model::{
    ConflictSide, FileKey, Projects, PullRequestLists, Source,
    fixtures::{
        self, CONFLICTED_SAMPLE, FakeForge, FakeLanguageServers, HARBOR_ROOT, LANGUAGE_SAMPLE,
        SYNTAX_SAMPLE, TARKKA_ROOT,
    },
};
use settings::Scope;
use theme::{ActiveTheme, DensityPreset, Theme, dp};

use super::{
    Editor, Mode,
    hover::word_at,
    keys::{FindPrevious, OpenFind},
    pane_render::{EMPTY_RESULT, EmptyResult},
    wrap::{SOFT_WRAP, WRAP_INDENT, WrapIndent},
};
use crate::blame::BLAME;

impl Editor {
    pub fn type_at(&mut self, offset: usize, text: &str, cx: &mut Context<Self>) {
        self.insert(Some(offset..offset), text, cx);
    }

    pub fn type_in_result(&mut self, conflict: usize, text: &str, cx: &mut Context<Self>) {
        let line = self.conflicts.framed()[conflict].lines.start;
        if let Some(offset) = self.text(cx).map(|it| it.line_to_byte(line)) {
            self.type_at(offset, text, cx);
        }
    }

    fn find_text(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(&OpenFind, window, cx);
        if let Some(find) = &self.find {
            let input = find.input.clone();
            input.update(cx, |input, cx| input.set_text(query.to_string(), cx));
        }
        // At once, so a mock can step on from there.
        self.find_typed(cx);
    }

    fn offset_of(&self, words: &str, cx: &App) -> usize {
        let text = self.text(cx).expect("the sample is open").to_string();
        text.find(words).expect("the sample has the text")
    }

    pub fn show_link(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.link = self.text(cx).map(|text| word_at(text, offset));
        cx.notify();
    }
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        Mock::new("editor", "syntax_changes", editor).size(760., 390.),
        // Slim enough that the longer lines wrap, with the changed words filled on every row.
        Mock::new("editor", "wrapped", editor).size(320., 520.),
        Mock::new("editor", "wrapped_at_column_0_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            WRAP_INDENT.set(WrapIndent::Edge, cx);
            editor(window, cx)
        })
        .size(320., 380.),
        Mock::new("editor", "unwrapped", |window, cx| {
            SOFT_WRAP.set(false, cx);
            editor(window, cx)
        })
        .size(320., 390.),
        Mock::new("editor", "find", |window, cx| {
            finding("preview", window, cx)
        })
        .size(760., 390.),
        // Stepped back to a match in a removed line, above the two in the lines that replaced it.
        Mock::new("editor", "find_removed", |window, cx| {
            finding_back("final", window, cx)
        })
        .size(760., 390.),
        // The whole file, since only its longer runs show the bands.
        Mock::new("editor", "blame", |window, cx| {
            blamed(Mode::File, window, cx)
        })
        .size(760., 620.),
        Mock::new("editor", "blame_light", |window, cx| {
            cx.set_global(Theme::tarkka_light());
            blamed(Mode::File, window, cx)
        })
        .size(760., 620.),
        Mock::new("editor", "blame_card", |window, cx| {
            blame_card(2, window, cx)
        })
        .size(760., 420.),
        Mock::new("editor", "blame_card_uncommitted", |window, cx| {
            blame_card(3, window, cx)
        })
        .size(760., 200.),
        // Folded and slim enough to wrap.
        Mock::new("editor", "blame_wrapped", |window, cx| {
            blamed(Mode::Changes, window, cx)
        })
        .size(380., 520.),
        Mock::new("editor", "selection", selection).size(760., 390.),
        Mock::new("editor", "menu", |window, cx| {
            menu("private final int limit", window, cx)
        })
        .size(760., 420.),
        Mock::new("editor", "menu_nothing_selected", |window, cx| {
            menu("", window, cx)
        })
        .size(760., 420.),
        // The server's colors over tree-sitter's, in a theme that gives parameters their own.
        Mock::new("editor", "language_colors_paper", |window, cx| {
            cx.set_global(Theme::tarkka_paper());
            language(None, window, cx)
        })
        .size(760., 620.),
        Mock::new("editor", "language_hover", |window, cx| {
            language(Some(Then::Rests("shorten(&greeting)")), window, cx)
        })
        .size(760., 620.),
        // Ctrl held with the pointer on a call, which a click goes to the definition of.
        Mock::new("editor", "language_link", |window, cx| {
            language(Some(Then::HoldsCtrl("shorten(&greeting)")), window, cx)
        })
        .size(760., 620.),
        // A conflicted file outside the conflict screen: each conflict as its two sides, to read.
        Mock::new("editor", "conflicts", conflicted).size(712., 440.),
        // The same file on the conflict screen, in three panes: ours, the result and theirs.
        Mock::new("editor", "panes", |window, cx| panes(&[], window, cx)).size(940., 480.),
        Mock::new("editor", "panes_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            panes(&[], window, cx)
        })
        .size(940., 400.),
        // One side of each answer, above a conflict still waiting.
        Mock::new("editor", "panes_light", |window, cx| {
            const ANSWERS: &[(ConflictSide, Answer)] = &[
                (ConflictSide::Ours, Answer::Dismissed),
                (ConflictSide::Theirs, Answer::Accepted),
            ];
            cx.set_global(Theme::tarkka_light());
            panes(ANSWERS, window, cx)
        })
        .size(940., 480.),
        // Theirs clicked in, which shows in the result while ours waits for its answer.
        Mock::new("editor", "panes_theirs_accepted", |window, cx| {
            panes(&[(ConflictSide::Theirs, Answer::Accepted)], window, cx)
        })
        .size(940., 480.),
        // Both sides clicked in, theirs first, with the result as tall as the sides, which the
        // setting can keep it at.
        Mock::new("editor", "panes_open_settled", |window, cx| {
            const ANSWERS: &[(ConflictSide, Answer)] = &[
                (ConflictSide::Theirs, Answer::Accepted),
                (ConflictSide::Ours, Answer::Accepted),
            ];
            EMPTY_RESULT.set(EmptyResult::Open, cx);
            panes(ANSWERS, window, cx)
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

fn editor(window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        Mode::Changes,
        |_, _, _, _| {},
        window,
        cx,
    )
}

fn blamed(mode: Mode, window: &mut Window, cx: &mut App) -> AnyView {
    crate::declare_settings(cx);
    BLAME.set(true, cx);
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        mode,
        |_, _, _, _| {},
        window,
        cx,
    )
}

/// The pointer rests on blame beside `row`.
fn blame_card(row: usize, window: &mut Window, cx: &mut App) -> AnyView {
    crate::declare_settings(cx);
    BLAME.set(true, cx);
    let forge = FakeForge::default();
    forge.bring("7edb2ff", 868);
    let lists = cx.new(|_| PullRequestLists::new(Some(Arc::new(forge))));
    PullRequestLists::set_global(lists, cx);
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        Mode::File,
        move |editor, _, _, cx| {
            let document = editor.document.clone().unwrap();
            let show = move |editor: &mut Editor, _, cx: &mut Context<Editor>| {
                editor.rest_on_blame(row, Duration::ZERO, cx)
            };
            cx.observe(&document, show).detach();
        },
        window,
        cx,
    )
}

/// From the middle of a line to the middle of another, over lines longer and shorter than the ones
/// next to them.
fn selection(window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        Mode::File,
        |editor, _, _, cx| {
            let (start, end) = (
                editor.offset_of("private", cx),
                editor.offset_of("return", cx),
            );
            (editor.selection).select(start..end + "ret".len());
        },
        window,
        cx,
    )
}

/// Right-clicked with `selected` selected.
fn menu(selected: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        Mode::File,
        move |editor, _, window, cx| {
            let start = editor.offset_of(selected, cx);
            (editor.selection).select(start..start + selected.len());
            let at = point(dp(300.), dp(70.)).map(|it| it.to_pixels(window.rem_size()));
            editor.open_menu(at, window, cx);
            editor.menu.highlight(Some(3));
        },
        window,
        cx,
    )
}

fn conflicted(window: &mut Window, cx: &mut App) -> AnyView {
    open(
        HARBOR_ROOT,
        CONFLICTED_SAMPLE,
        Mode::File,
        |editor, _, _, cx| editor.set_conflicted(true, cx),
        window,
        cx,
    )
}

impl Editor {
    /// A mock is the state at rest, so accepted lines land at once.
    pub(crate) fn land_lines(&mut self) {
        self.panes.stop_sliding();
    }
}

/// Shows [`conflicted`] in three panes, after the first conflict's sides got `answers`.
fn panes(answers: &'static [(ConflictSide, Answer)], window: &mut Window, cx: &mut App) -> AnyView {
    open(
        HARBOR_ROOT,
        CONFLICTED_SAMPLE,
        Mode::File,
        move |editor, projects, _, cx| {
            editor.on_conflict_screen = true;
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
                    editor.set_conflict_sides(sides.documents(), cx);
                    for &(side, answer) in answers {
                        editor.answer(0, side, Some(answer), cx);
                    }
                    editor.land_lines();
                })
            })
            .detach();
        },
        window,
        cx,
    )
}

fn finding(query: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        Mode::Changes,
        move |editor, _, window, cx| Then::Finds(query).happen(editor, window, cx),
        window,
        cx,
    )
}

/// Steps back from the match the query selected.
fn finding_back(query: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        SYNTAX_SAMPLE,
        Mode::Changes,
        move |editor, _, window, cx| {
            Then::Finds(query).happen(editor, window, cx);
            editor.find_previous(&FindPrevious, window, cx);
        },
        window,
        cx,
    )
}

#[derive(Clone, Copy)]
enum Then {
    Rests(&'static str),
    HoldsCtrl(&'static str),
    Finds(&'static str),
}

impl Then {
    fn happen(self, editor: &mut Editor, window: &mut Window, cx: &mut Context<Editor>) {
        match self {
            Then::Rests(on) => {
                // About where the text is, past the line numbers.
                let x = dp(300.).to_pixels(window.rem_size());
                editor.hover(editor.offset_of(on, cx), x, cx);
            }
            Then::HoldsCtrl(on) => editor.show_link(editor.offset_of(on, cx), cx),
            Then::Finds(query) => editor.find_text(query, window, cx),
        }
    }
}

fn language(then: Option<Then>, window: &mut Window, cx: &mut App) -> AnyView {
    open(
        TARKKA_ROOT,
        LANGUAGE_SAMPLE,
        Mode::File,
        move |editor, _, window, cx| {
            if let Some(then) = then {
                then.happen(editor, window, cx);
            }
        },
        window,
        cx,
    )
}

/// `then` runs once the file is open.
fn open(
    root: &'static str,
    path: &str,
    mode: Mode,
    then: impl FnOnce(&mut Editor, &Entity<Projects>, &mut Window, &mut Context<Editor>) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    crate::declare_settings(cx);
    let projects = cx.new(|cx| {
        let mut projects = fixtures::trusting(Arc::default());
        projects.as_of = Some(fixtures::as_of());
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx);
        projects
    });
    let key = FileKey {
        source: Source::Uncommitted,
        path: path.into(),
    };
    let open = projects.update(cx, |projects, cx| {
        projects.open_document(root.into(), key.clone(), cx)
    });
    let source = projects.clone();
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
        Editor::new(Scope::Everywhere, window, cx).blames(source, root.into(), cx)
    });
    cx.new(|_| Frame(editor)).into()
}

struct Frame(Entity<Editor>);

impl Render for Frame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().colors.surface_app)
            .font_family(cx.theme().fonts.ui.clone())
            .child(self.0.clone())
    }
}
