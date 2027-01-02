//! A Markdown file in the main view: as a page to read, as text, and in half of it.

use gpui::{AnyView, App, Context, Window};
use mock::Mock;
use model::{
    GitBackend as _, Projects,
    fixtures::{self, FakeGit, TARKKA, TARKKA_ROOT},
};

use super::framed_on;
use crate::{
    mock_window,
    project::{Panel, ProjectView, main_view::split::Side},
};

const WITH_IMAGE: &[u8] = b"# Ferry\n\nThe icon is in the worktree, beside this file.\n\n![The icon](ferry.png)\n\n![One that isn't there](missing.png)\n\nSee [the design](docs/design.md).\n";

pub(super) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("markdown", "opened", |window, cx| {
            on_readme(|_, _, _| {}, window, cx)
        }),
        mock_window::mock("markdown", "with_changes", |window, cx| {
            framed_on(
                fixtures::projects(cx),
                TARKKA,
                |view, _, cx| {
                    (view.main_view).update(cx, |main_view, cx| {
                        main_view.select_uncommitted_path("docs/design.md".as_ref(), cx)
                    })
                },
                window,
                cx,
            )
        }),
        mock_window::mock("markdown", "with_an_image", |window, cx| {
            let git = FakeGit::default();
            let image = include_bytes!("../../../../model/src/fixtures/pictures/ours.png");
            for (path, contents) in [("ferry.png", &image[..]), ("README.md", WITH_IMAGE)] {
                git.write_file(TARKKA_ROOT.as_ref(), path.as_ref(), contents)
                    .expect("a sample worktree");
            }
            let projects = fixtures::projects_with_first(git, Vec::new(), cx);
            on_files(projects, &["README.md"], |_, _, _| {}, window, cx)
        }),
        mock_window::mock("markdown", "side_by_side", |window, cx| {
            on_readme(
                |view, window, cx| {
                    view.main_view
                        .update(cx, |main_view, cx| main_view.show_side_by_side(window, cx))
                },
                window,
                cx,
            )
        }),
        mock_window::mock("markdown", "in_a_half", |window, cx| {
            on_readme(
                |view, window, cx| {
                    let main_view = view.main_view.clone();
                    main_view.update(cx, |main_view, cx| {
                        main_view.split_tab(1, Side::Right, window, cx)
                    });
                },
                window,
                cx,
            )
        }),
    ]
}

fn on_readme(
    then: fn(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let files = &["crates/ui/src/root.rs", "README.md"];
    on_files(fixtures::projects(cx), files, then, window, cx)
}

/// The Files panel with `files` open, the last of them shown.
fn on_files(
    projects: Projects,
    files: &'static [&str],
    then: fn(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    framed_on(
        projects,
        TARKKA,
        move |view, window, cx| {
            view.show_panel(Panel::Files, cx);
            for path in files {
                (view.main_view).update(cx, |main_view, cx| {
                    main_view.select_uncommitted_path(path.as_ref(), cx)
                });
            }
            then(view, window, cx);
        },
        window,
        cx,
    )
}
