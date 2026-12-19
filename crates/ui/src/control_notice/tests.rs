use gpui::{AppContext as _, TestAppContext};
use model::Origin;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    Fetch,
    Pull,
    Push,
}

#[derive(Default)]
struct View {
    notices: ControlNotice<Control>,
}

fn slots(view: &mut View) -> &mut ControlNotice<Control> {
    &mut view.notices
}

fn failed(title: &str) -> Notice {
    Notice::failed(title.to_owned(), Origin::Git, &anyhow::anyhow!("refused"))
}

fn tooltip_on(notices: &ControlNotice<Control>) -> Vec<Control> {
    [Control::Fetch, Control::Pull, Control::Push]
        .into_iter()
        .filter(|&control| notices.tooltip(control).is_some())
        .collect()
}

#[gpui::test]
fn each_control_keeps_its_own_notice_and_one_tooltip_shows(cx: &mut TestAppContext) {
    let view = cx.new(|_| View::default());
    view.update(cx, |view, cx| {
        view.notices
            .show(Control::Pull, failed("Couldn't pull"), slots, cx)
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    view.update(cx, |view, cx| {
        view.notices
            .show(Control::Push, failed("Couldn't push"), slots, cx);
        let fetched = Notice::done("Fetched", Origin::Git);
        view.notices.show(Control::Fetch, fetched, slots, cx);
    });
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.notices.on(Control::Pull).unwrap().title,
            "Couldn't pull"
        );
        assert_eq!(view.notices.on(Control::Fetch).unwrap().title, "Fetched");
        assert_eq!(tooltip_on(&view.notices), [Control::Push]);
    });

    view.update(cx, |view, _| view.notices.hover(Control::Pull, true));
    view.read_with(cx, |view, _| {
        assert_eq!(tooltip_on(&view.notices), [Control::Pull])
    });
    view.update(cx, |view, _| view.notices.hover(Control::Pull, false));

    // Pull's time runs out first, and Push's tooltip stays.
    cx.executor().advance_clock(Duration::from_millis(2500));
    view.read_with(cx, |view, _| {
        assert!(view.notices.on(Control::Pull).is_none());
        assert_eq!(tooltip_on(&view.notices), [Control::Push]);
    });
}

#[gpui::test]
fn the_older_failure_says_why_once_the_newer_one_is_cleared(cx: &mut TestAppContext) {
    let view = cx.new(|_| View::default());
    view.update(cx, |view, cx| {
        view.notices
            .show(Control::Pull, failed("Couldn't pull"), slots, cx)
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    view.update(cx, |view, cx| {
        view.notices
            .show(Control::Push, failed("Couldn't push"), slots, cx);
        view.notices.clear(Control::Push);
    });
    view.read_with(cx, |view, _| {
        assert_eq!(tooltip_on(&view.notices), [Control::Pull])
    });
}
