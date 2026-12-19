use gpui::{AnyWindowHandle, TestAppContext};

use super::*;

/// An overlay in a window of its own.
fn overlay(cx: &mut TestAppContext) -> (Entity<NoticeOverlay>, AnyWindowHandle) {
    cx.update(theme::init);
    let window = cx.add_window(NoticeOverlay::new);
    (window.root(cx).unwrap(), window.into())
}

#[gpui::test]
fn an_error_toasts_until_its_time_runs_out_and_stays_held(cx: &mut TestAppContext) {
    let (overlay, _) = overlay(cx);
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
    cx.run_until_parked();
    let id = overlay.read_with(cx, |overlay, _| overlay.toasts[0].id);

    // Held while the pointer is on it, however long that is.
    overlay.update(cx, |overlay, cx| overlay.hover(id, true, cx));
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    overlay.read_with(cx, |overlay, _| assert_eq!(overlay.toasts.len(), 1));

    overlay.update(cx, |overlay, cx| overlay.hover(id, false, cx));
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    overlay.read_with(cx, |overlay, _| assert!(overlay.toasts.is_empty()));
    notices.read_with(cx, |notices, _| assert_eq!(notices.counts(), (1, 0)));
}

#[gpui::test]
fn a_toast_under_the_pointer_in_one_window_stays_in_every_window(cx: &mut TestAppContext) {
    let (first, _) = overlay(cx);
    let (second, _) = overlay(cx);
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
    cx.run_until_parked();
    let id = first.read_with(cx, |overlay, _| overlay.toasts[0].id);
    let toasting = |cx: &mut TestAppContext| {
        let shown = |overlay: &Entity<NoticeOverlay>, cx: &mut TestAppContext| {
            overlay.read_with(cx, |overlay, _| overlay.toasts.len())
        };
        (shown(&first, cx), shown(&second, cx))
    };

    // The second window's time runs out, but the first window holds the toast.
    first.update(cx, |overlay, cx| overlay.hover(id, true, cx));
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    assert_eq!(toasting(cx), (1, 1));

    first.update(cx, |overlay, cx| overlay.hover(id, false, cx));
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    assert_eq!(toasting(cx), (0, 0));
}

#[gpui::test]
fn closing_a_window_lets_go_of_the_toast_it_held(cx: &mut TestAppContext) {
    let (closing, window) = overlay(cx);
    let (staying, _) = overlay(cx);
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
    cx.run_until_parked();
    let id = closing.read_with(cx, |overlay, _| overlay.toasts[0].id);
    closing.update(cx, |overlay, cx| overlay.hover(id, true, cx));
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    drop(closing);
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    staying.read_with(cx, |overlay, _| assert!(overlay.toasts.is_empty()));
}
