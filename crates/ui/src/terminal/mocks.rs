use std::{path::Path, sync::Arc};

use gpui::{AnyView, App, AppContext, Focusable, Window};
use mock::Mock;
use model::{
    GridSize, Terminals,
    fixtures::{FakePty, TARKKA_ROOT},
};
use theme::DensityPreset;

use super::TerminalView;

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        Mock::new("terminal", "running", |window, cx| {
            shell(TARKKA_ROOT, "cargo test palette\r", true, window, cx)
        }),
        Mock::new("terminal", "not_focused", |window, cx| {
            shell(TARKKA_ROOT, "cargo test palette\r", false, window, cx)
        }),
        Mock::new("terminal", "exited", |window, cx| {
            shell(TARKKA_ROOT, "cargo test palette\rexit\r", true, window, cx)
        }),
        Mock::new("terminal", "failed", |window, cx| {
            shell("~/Projects/gone", "", true, window, cx)
        }),
        Mock::new("terminal", "running_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            shell(TARKKA_ROOT, "cargo test palette\r", true, window, cx)
        }),
    ]
    .into_iter()
    .map(|mock| mock.size(1100., 560.))
    .collect()
}

/// A terminal on the sample shell in `folder`, with `typed` typed into it.
fn shell(folder: &str, typed: &str, focused: bool, window: &mut Window, cx: &mut App) -> AnyView {
    let terminals = cx.new(|_| Terminals::new(Some(Arc::new(FakePty::default()))));
    let size = GridSize { rows: 24, cols: 80 };
    let terminal = terminals
        .update(cx, |terminals, cx| {
            terminals.open(Path::new(folder), size, cx)
        })
        .expect("the sample shell is available");
    terminal.update(cx, |terminal, cx| terminal.write(typed.as_bytes(), cx));
    let view = cx.new(|cx| TerminalView::new(terminal, window, cx));
    if focused {
        window.focus(&view.focus_handle(cx), cx);
    }
    view.into()
}
