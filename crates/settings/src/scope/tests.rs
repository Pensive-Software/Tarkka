use gpui::{Empty, TestAppContext};

use super::*;

#[gpui::test]
fn a_window_reads_its_scope_until_it_closes(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| Empty);
    let shown = window
        .update(cx, |_, window, cx| {
            Scope::Project(ProjectId(4)).show_in(window, cx);
            Scope::of(window, cx)
        })
        .unwrap();
    assert_eq!(shown, Scope::Project(ProjectId(4)));
    window
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(cx.global::<WindowScopes>().0.is_empty()));
}
