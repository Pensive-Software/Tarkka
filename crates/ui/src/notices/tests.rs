use gpui::{AnyWindowHandle, TestAppContext, VisualTestContext};

use super::*;

fn overlay(cx: &mut TestAppContext) -> (Entity<NoticeOverlay>, AnyWindowHandle) {
    crate::test_support::init(cx);
    let window = cx.add_window(NoticeOverlay::new);
    (window.root(cx).unwrap(), window.into())
}

/// Reports an error, which toasts until its time runs out.
fn fetch_failed(cx: &mut TestAppContext) -> Entity<Notices> {
    let notices = cx.update(Notices::global);
    notices.update(cx, |notices, cx| {
        notices.report(
            Notice {
                severity: Severity::Error,
                origin: Origin::Git,
                title: "Fetch failed".into(),
                detail: None,
            },
            cx,
        )
    });
    notices
}

#[gpui::test]
fn an_error_toasts_until_its_time_runs_out_and_stays_held(cx: &mut TestAppContext) {
    let (overlay, _) = overlay(cx);
    let notices = fetch_failed(cx);
    cx.run_until_parked_with_frame();
    let id = overlay.read_with(cx, |overlay, _| overlay.toasts[0].id);

    // Held while the pointer is on it, however long that is.
    overlay.update(cx, |overlay, cx| overlay.hover(id, true, cx));
    cx.advance_clock(Duration::from_secs(10));
    cx.run_until_parked_with_frame();
    overlay.read_with(cx, |overlay, _| assert_eq!(overlay.toasts.len(), 1));

    overlay.update(cx, |overlay, cx| overlay.hover(id, false, cx));
    cx.advance_clock(Duration::from_secs(3));
    cx.run_until_parked_with_frame();
    overlay.read_with(cx, |overlay, _| assert!(overlay.toasts.is_empty()));
    notices.read_with(cx, |notices, _| assert_eq!(notices.counts(), (1, 0)));
}

#[gpui::test]
fn a_toast_under_the_pointer_in_one_window_stays_in_every_window(cx: &mut TestAppContext) {
    let (first, _) = overlay(cx);
    let (second, _) = overlay(cx);
    fetch_failed(cx);
    cx.run_until_parked_with_frame();
    let id = first.read_with(cx, |overlay, _| overlay.toasts[0].id);
    let toasting = |cx: &mut TestAppContext| {
        let shown = |overlay: &Entity<NoticeOverlay>, cx: &mut TestAppContext| {
            overlay.read_with(cx, |overlay, _| overlay.toasts.len())
        };
        (shown(&first, cx), shown(&second, cx))
    };

    // The second window's time runs out, but the first window holds the toast.
    first.update(cx, |overlay, cx| overlay.hover(id, true, cx));
    cx.advance_clock(Duration::from_secs(10));
    cx.run_until_parked_with_frame();
    assert_eq!(toasting(cx), (1, 1));

    first.update(cx, |overlay, cx| overlay.hover(id, false, cx));
    cx.advance_clock(Duration::from_secs(10));
    cx.run_until_parked_with_frame();
    assert_eq!(toasting(cx), (0, 0));
}

#[gpui::test]
fn closing_a_window_lets_go_of_the_toast_it_held(cx: &mut TestAppContext) {
    let (closing, window) = overlay(cx);
    let (staying, _) = overlay(cx);
    fetch_failed(cx);
    cx.run_until_parked_with_frame();
    let id = closing.read_with(cx, |overlay, _| overlay.toasts[0].id);
    closing.update(cx, |overlay, cx| overlay.hover(id, true, cx));
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    drop(closing);
    cx.advance_clock(Duration::from_secs(10));
    cx.run_until_parked_with_frame();
    staying.read_with(cx, |overlay, _| assert!(overlay.toasts.is_empty()));
}

#[gpui::test]
fn an_errors_timer_runs_down_by_the_executors_clock_and_holds_under_the_pointer(
    cx: &mut TestAppContext,
) {
    crate::test_support::init(cx);
    let (overlay, ref mut cx) = cx.add_window_view(NoticeOverlay::new);
    fetch_failed(cx);
    cx.run_until_parked_with_frame();
    let id = overlay.read_with(cx, |overlay, _| overlay.toasts[0].id);
    let full = cx.debug_bounds("toast-timer").expect("drawn").size.width;
    // How much of the toast's time the line shows left, after `passed` more of it.
    let left_after = |passed: Duration, cx: &mut VisualTestContext| {
        cx.advance_clock(passed);
        cx.update(|window, cx| window.run_next_frame_callbacks(cx));
        cx.run_until_parked_with_frame();
        cx.debug_bounds("toast-timer").expect("drawn").size.width / full
    };
    let quarter = Duration::from_secs(TOAST_SECONDS.default.into()) / 4;
    let near = |left: f32, expected: f32| assert!((left - expected).abs() < 0.01, "{left}");

    near(left_after(quarter, cx), 0.75);
    overlay.update(cx, |overlay, cx| overlay.hover(id, true, cx));
    near(left_after(quarter, cx), 0.75);
    overlay.update(cx, |overlay, cx| overlay.hover(id, false, cx));
    near(left_after(quarter, cx), 0.5);
}
