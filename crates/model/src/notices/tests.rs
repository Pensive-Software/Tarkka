use gpui::TestAppContext;

use super::*;
use crate::Origin;

fn notice(severity: Severity, title: &'static str) -> Notice {
    Notice {
        severity,
        origin: Origin::Config,
        title: title.into(),
        detail: None,
    }
}

#[gpui::test]
fn each_severity_goes_where_it_belongs(cx: &mut TestAppContext) {
    let notices = cx.new(|_| Notices::default());
    notices.update(cx, |notices, cx| {
        notices.report(notice(Severity::Success, "Cloned"), cx);
        notices.report(notice(Severity::Warning, "Unknown setting"), cx);
        notices.report(notice(Severity::Error, "Couldn't read"), cx);
        let toasts: Vec<_> = notices
            .toasts()
            .iter()
            .map(|(_, n)| n.title.clone())
            .collect();
        assert_eq!(toasts, ["Cloned", "Couldn't read"]);
        let held: Vec<_> = notices
            .held()
            .iter()
            .map(|h| h.notice.title.clone())
            .collect();
        assert_eq!(held, ["Couldn't read", "Unknown setting"]);
        assert_eq!(notices.counts(), (1, 1));
    });
}

#[gpui::test]
fn a_warning_the_person_waits_for_toasts_and_is_held(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Notices::toast(notice(Severity::Warning, "It left"), cx);
        let notices = Notices::global(cx).read(cx);
        assert_eq!((notices.toasts().len(), notices.counts()), (1, (0, 1)));
    });
}

#[gpui::test]
fn a_notice_shown_on_its_control_is_held_without_a_toast(cx: &mut TestAppContext) {
    let notices = cx.new(|_| Notices::default());
    notices.update(cx, |notices, cx| {
        notices.report_shown(notice(Severity::Error, "Couldn't push"), cx);
        assert!(notices.toasts().is_empty());
        assert_eq!(notices.counts(), (1, 0));
    });
}

#[gpui::test]
fn a_repeat_counts_instead_of_adding_a_row(cx: &mut TestAppContext) {
    let notices = cx.new(|_| Notices::default());
    notices.update(cx, |notices, cx| {
        for _ in 0..3 {
            notices.report(notice(Severity::Warning, "Unknown setting"), cx);
        }
        let held = notices.held();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].count, 3);
        assert_eq!(notices.errors_reported(), 0);
        notices.report(notice(Severity::Error, "Couldn't push"), cx);
        notices.report(notice(Severity::Error, "Couldn't push"), cx);
        assert_eq!(notices.errors_reported(), 2);
    });
}
