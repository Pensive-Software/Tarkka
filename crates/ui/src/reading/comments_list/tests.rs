use gpui::{TestAppContext, VisualTestContext, point};

use crate::{
    reading::{
        comments::Status,
        saving::tests::Shown,
        tests::{settle, wheel},
    },
    test_support::px,
};

#[gpui::test]
fn the_wheel_scrolls_the_comments_list_with_the_pointer_on_its_title(cx: &mut TestAppContext) {
    let page = Shown::new(cx);
    let (view, cx) = (page.view(), page.cx);
    view.update(cx, |view, cx| view.open_comments(Status::OnForge, cx));
    settle(cx);
    let scrolled = |cx: &mut VisualTestContext| {
        view.update(cx, |view, _| {
            -view.comment_list.scroll().handle().offset().y
        })
    };
    let title = view.read_with(cx, |view, _| {
        let list = view.comment_list.bounds.get().unwrap();
        list.origin + point(px(40.), px(8.))
    });
    wheel(cx, title);
    assert_eq!(scrolled(cx), px(10.));
    wheel(cx, title);
    assert_eq!(scrolled(cx), px(20.));
}
