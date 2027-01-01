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
    fetch_failed(cx);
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
fn a_toast_under_the_pointer_as_its_work_ends_stays_until_the_pointer_leaves(
    cx: &mut TestAppContext,
) {
    let (overlay, _) = overlay(cx);
    let notices = cx.update(Notices::global);
    let pushing = Notice::working("Pushing", Origin::Git);
    let id = notices.update(cx, |notices, cx| notices.start(pushing, cx));
    cx.run_until_parked();
    overlay.update(cx, |overlay, cx| overlay.hover(id, true, cx));
    let pushed = Notice::done("Pushed", Origin::Git);
    notices.update(cx, |notices, cx| notices.turn(id, pushed, cx));
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    overlay.read_with(cx, |overlay, _| assert_eq!(overlay.toasts.len(), 1));

    overlay.update(cx, |overlay, cx| overlay.hover(id, false, cx));
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    overlay.read_with(cx, |overlay, _| assert!(overlay.toasts.is_empty()));
}

#[gpui::test]
fn closing_a_window_lets_go_of_the_toast_it_held(cx: &mut TestAppContext) {
    let (closing, window) = overlay(cx);
    let (staying, _) = overlay(cx);
    fetch_failed(cx);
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

#[gpui::test]
fn an_errors_timer_runs_down_by_the_executors_clock_and_holds_under_the_pointer(
    cx: &mut TestAppContext,
) {
    crate::test_support::init(cx);
    let (overlay, cx) = cx.add_window_view(NoticeOverlay::new);
    fetch_failed(cx);
    cx.run_until_parked();
    let id = overlay.read_with(cx, |overlay, _| overlay.toasts[0].id);
    let full = cx.debug_bounds("toast-timer").expect("drawn").size.width;
    // How much of the toast's time the line shows left, after `passed` more of it.
    let left_after = |passed: Duration, cx: &mut VisualTestContext| {
        cx.executor().advance_clock(passed);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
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

#[gpui::test]
fn a_toast_shows_its_time_left_unless_it_s_a_success(cx: &mut TestAppContext) {
    crate::test_support::init(cx);
    let (_, cx) = cx.add_window_view(NoticeOverlay::new);
    for (severity, timed) in [(Severity::Success, false), (Severity::Warning, true)] {
        let notice = Notice {
            severity,
            ..Notice::done("Left the queue", Origin::Forge)
        };
        cx.update(|_, cx| Notices::toast(notice, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("toast:Left the queue").is_some());
        assert_eq!(cx.debug_bounds("toast-timer").is_some(), timed);
    }
}

#[gpui::test]
fn copying_a_notice_gives_its_paths_in_full(cx: &mut TestAppContext) {
    crate::test_support::init(cx);
    cx.update(|cx| {
        cx.set_global(Desktop {
            home: Some("/home/you".into()),
            ..Desktop::default()
        });
    });
    let (_, cx) = cx.add_window_view(NoticeOverlay::new);
    let error = anyhow::anyhow!("`git fetch` failed in /home/you/code/app: refused");
    let title = "Couldn't open /home/you/code/app";
    cx.update(|_, cx| Notices::post(Notice::failed(title, Origin::Git, &error), cx));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("toast:Couldn't open ~/code/app").is_some(),
        "the toast shortens the path"
    );

    let copy = cx.debug_bounds("copy").expect("drawn");
    cx.simulate_click(copy.center(), gpui::Modifiers::none());
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    let whole = "Couldn't open /home/you/code/app\n\
        `git fetch` failed in /home/you/code/app: refused";
    assert_eq!(copied.as_deref(), Some(whole));
}
