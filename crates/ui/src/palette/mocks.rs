//! The command palette's mocks, drawn without the window it opens over, and what they do to it.

use gpui::{AnyView, App, AppContext, Context, Entity, Focusable, Window, div, prelude::*};
use mock::Mock;
use model::{
    ProjectId, Projects,
    fixtures::{self, HARBOR, TARKKA},
};
use theme::{DensityPreset, dp};

use super::{Keyword, PaletteView, Tab, TitleMenu};
use crate::{editor::Editor, mock_window, root::PALETTE_HEIGHT};

impl PaletteView {
    /// Selects the row at `index`, as the arrow keys would.
    pub(crate) fn select(&mut self, index: usize) {
        self.selected = index;
    }

    /// Shows the row at `index` deleting what it names, as when Git is still at it.
    pub(crate) fn show_deleting(&mut self, index: usize, cx: &mut Context<Self>) {
        let row = self.item(index, cx);
        let deletion = row.and_then(|item| self.deletion(&item.action, cx));
        let operation = deletion.and_then(|it| it.operation(self.projects.read(cx)));
        if let Some(operation) = operation {
            (self.projects).update(cx, |projects, _| projects.show_running(operation));
        }
    }
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock("typing", |window, cx| {
            on(
                TARKKA,
                |palette, cx| palette.set_query("gui", cx),
                window,
                cx,
            )
        }),
        mock("active", |window, cx| {
            on(
                TARKKA,
                |palette, cx| palette.set_tab(Tab::Active, cx),
                window,
                cx,
            )
        }),
        mock("commands", |window, cx| {
            let commands = |palette: &mut PaletteView, cx: &mut Context<_>| {
                palette.set_open_file(Some("crates/components/src/palette.rs".into()));
                palette.set_tab(Tab::Commands, cx);
            };
            on(TARKKA, commands, window, cx)
        }),
        mock("settings", |window, cx| {
            on(
                TARKKA,
                |palette, cx| narrow(palette, Keyword::Setting, "", cx),
                window,
                cx,
            )
        }),
        mock("scoped", |window, cx| {
            let harbor = Keyword::Project(Some(HARBOR));
            on(
                TARKKA,
                move |palette, cx| narrow(palette, harbor, "fix", cx),
                window,
                cx,
            )
        }),
        mock("no_results", |window, cx| {
            let harbor = Keyword::Project(Some(HARBOR));
            on(
                TARKKA,
                move |palette, cx| narrow(palette, harbor, "qwerty", cx),
                window,
                cx,
            )
        }),
        mock("merge", |window, cx| {
            on(
                TARKKA,
                |palette, cx| narrow(palette, Keyword::Merge, "mas", cx),
                window,
                cx,
            )
        }),
        mock("clone", |window, cx| {
            // ~ is where the samples live, so the Projects folder is beside them.
            cx.set_global(model::Desktop {
                home: Some("~".into()),
                ..model::Desktop::default()
            });
            let url = "https://github.com/zed-industries/zed.git";
            on(
                TARKKA,
                move |palette, cx| palette.set_query(url, cx),
                window,
                cx,
            )
        }),
        mock("clone_keyword", |window, cx| {
            on(
                TARKKA,
                |palette, cx| narrow(palette, Keyword::Clone, "", cx),
                window,
                cx,
            )
        }),
        mock("line_typed", |window, cx| {
            // The palette holds the editor weakly, so the window it's in stays for as long.
            let tarkka = mock_window::tarkka(Some(TARKKA), window, cx);
            let view = tarkka.read(cx).project_view().expect("a project is open");
            let editor: Entity<Editor> = view.read(cx).main_view().read(cx).editor().clone();
            let line = move |palette: &mut PaletteView, cx: &mut Context<_>| {
                palette.editor = Some(editor.downgrade());
                narrow(palette, Keyword::Line, "16", cx);
            };
            let palette = palette_on(fixtures::projects(cx), TARKKA, line, window, cx);
            alone(palette, tarkka, cx)
        }),
        mock("stashes", |window, cx| {
            let stashed = fixtures::stashed_projects(|_| {}, cx);
            let stashes = |palette: &mut PaletteView, cx: &mut Context<_>| {
                narrow(palette, Keyword::Stash, "", cx)
            };
            on_projects(stashed, TARKKA, stashes, window, cx)
        }),
        mock("no_stashes", |window, cx| {
            on(
                TARKKA,
                |palette, cx| narrow(palette, Keyword::Stash, "", cx),
                window,
                cx,
            )
        }),
        mock("new_worktree_typing", |window, cx| {
            on(
                HARBOR,
                |palette, cx| narrow(palette, Keyword::Worktree, "fix/res", cx),
                window,
                cx,
            )
        }),
        // On fix/tooltip-clip, which is merged.
        mock("worktrees", |window, cx| {
            worktrees(|palette, _| palette.select(2), window, cx)
        }),
        mock("dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            worktrees(|palette, _| palette.select(2), window, cx)
        }),
        // agent/settings-search has uncommitted files.
        mock("worktree_asking", |window, cx| {
            worktrees(|palette, cx| palette.delete_row(1, cx), window, cx)
        }),
        // agent/settings-search, asked about and confirmed, while Git deletes it.
        mock("worktree_deleting", |window, cx| {
            worktrees(|palette, cx| palette.show_deleting(1, cx), window, cx)
        }),
        mock("menu_no_match", |window, cx| {
            let typed = |palette: &mut PaletteView, cx: &mut Context<_>| {
                palette.open_menu(TitleMenu::Branch, cx);
                palette.set_query("release/2", cx);
            };
            on_projects(fixtures::leftover_projects(cx), HARBOR, typed, window, cx)
        }),
    ]
}

/// A mock of the palette, in a window with a little room around it.
fn mock(name: &'static str, build: fn(&mut Window, &mut App) -> AnyView) -> Mock {
    Mock::new("palette", name, build).size(640., 560.)
}

/// Narrows the palette to `keyword`, with `query` typed after it.
fn narrow(palette: &mut PaletteView, keyword: Keyword, query: &str, cx: &mut Context<PaletteView>) {
    palette.set_keyword(Some(keyword), cx);
    palette.set_query(query, cx);
}

/// The palette over `project`'s window on the sample projects, set up by `setup`.
fn on(
    project: ProjectId,
    setup: impl FnOnce(&mut PaletteView, &mut Context<PaletteView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    on_projects(fixtures::projects(cx), project, setup, window, cx)
}

/// [`on`] with `projects`, a variation on the samples.
fn on_projects(
    projects: Projects,
    project: ProjectId,
    setup: impl FnOnce(&mut PaletteView, &mut Context<PaletteView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let palette = palette_on(projects, project, setup, window, cx);
    alone(palette, (), cx)
}

/// The palette on `worktree:` over harbor's window, with the worktrees agents left behind, set up
/// by `setup`.
fn worktrees(
    setup: fn(&mut PaletteView, &mut Context<PaletteView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let list = move |palette: &mut PaletteView, cx: &mut Context<PaletteView>| {
        narrow(palette, Keyword::Worktree, "", cx);
        // After the palette hears its query was cleared, which puts the selection back on top.
        let palette = cx.entity();
        cx.defer(move |cx| palette.update(cx, setup));
    };
    on_projects(fixtures::leftover_projects(cx), HARBOR, list, window, cx)
}

fn palette_on(
    projects: Projects,
    project: ProjectId,
    setup: impl FnOnce(&mut PaletteView, &mut Context<PaletteView>),
    window: &mut Window,
    cx: &mut App,
) -> Entity<PaletteView> {
    let projects = cx.new(|_| projects);
    mock_window::declare_settings(&projects, cx);
    let root = (projects.read(cx).project(project))
        .expect("it's a sample project")
        .repository
        .root
        .clone();
    let palette = cx.new(|cx| PaletteView::new(projects, cx));
    palette.update(cx, |palette, cx| {
        palette.reset(Some((project, root)), None, Tab::All, true, cx);
        setup(palette, cx);
    });
    window.focus(&palette.focus_handle(cx), cx);
    palette
}

/// Draws `palette` at the height the window gives it, and keeps `held` for as long.
fn alone<T: 'static>(palette: Entity<PaletteView>, held: T, cx: &mut App) -> AnyView {
    let draw = move |_: &App| {
        let _ = &held;
        div()
            .flex()
            .flex_col()
            .items_center()
            .p(dp(32.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h(PALETTE_HEIGHT)
                    .child(palette.clone()),
            )
            .into_any_element()
    };
    mock_window::alone(draw, cx)
}
