//! A Markdown file in the main view: as a page to read, as text, and in half of it.

use gpui::{AnyView, App, Context, Window};
use mock::Mock;
use model::fixtures::{self, TARKKA};

use super::framed_on;
use crate::{
    mock_window,
    project::{Panel, ProjectView, main_view::split::Side},
};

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
    framed_on(
        fixtures::projects(cx),
        TARKKA,
        move |view, window, cx| {
            view.show_panel(Panel::Files, cx);
            for path in ["crates/ui/src/root.rs", "README.md"] {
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
