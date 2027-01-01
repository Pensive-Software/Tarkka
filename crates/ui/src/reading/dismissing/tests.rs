use gpui::{Modifiers, MouseDownEvent, TestAppContext, point, size};

use crate::{
    reading::{
        ReadingView,
        comments::CommentId,
        replying::tests::REPLY,
        saving::tests::Shown,
        tests::{scrolled, settle},
    },
    test_support::px,
};

impl Shown<'_> {
    /// A click on the page, where nothing is over it.
    fn click_page(&mut self) {
        (self.cx).simulate_click(point(px(500.), px(700.)), Modifiers::none());
        settle(self.cx);
    }

    /// Clicks the button that opens the comments list and closes it.
    fn click_comments(&mut self) {
        let button = |view: &ReadingView, _: &_| view.comment_list.button.get().unwrap();
        let button = self.view().read_with(self.cx, button);
        self.cx.simulate_click(button.center(), Modifiers::none());
        settle(self.cx);
    }

    /// Steps to a comment on lines in the list, which moves the page, and starts a reply to it.
    fn reply_in_list(&mut self) -> CommentId {
        self.click_comments();
        self.press("space space a");
        self.cx.simulate_input(REPLY);
        settle(self.cx);
        self.chosen().unwrap()
    }

    fn chosen(&mut self) -> Option<CommentId> {
        let chosen = |view: &ReadingView, _: &_| view.comment_list.chosen();
        self.view().read_with(self.cx, chosen)
    }
}

#[gpui::test]
fn a_click_outside_a_form_closes_it_and_keeps_what_s_written(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    for (key, form) in [("r", "review-form"), ("m", "merge-form")] {
        page.press(key);
        page.cx.simulate_input("Late ");
        page.click(form);
        assert!(page.has(form), "a click in it does nothing");
        page.click_page();
        assert!(!page.has(form));
        page.press(key);
        page.cx.simulate_input("trains");
        page.click_page();
    }
    let text = page
        .on_forge
        .read_with(page.cx, |forge, _| forge.review().written.text.clone());
    assert_eq!(text, "Late trains");
}

#[gpui::test]
fn the_button_that_opened_a_form_closes_it(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.cx.simulate_resize(size(px(1800.), px(900.)));
    for (button, form) in [
        ("button:Submit review", "review-form"),
        ("button:Merge", "merge-form"),
    ] {
        let button = page.cx.debug_bounds(button).unwrap().center();
        page.cx.simulate_click(button, Modifiers::none());
        settle(page.cx);
        let opened = page.has(form);
        page.cx.simulate_click(button, Modifiers::none());
        settle(page.cx);
        assert_eq!((opened, page.has(form)), (true, false), "{form}");
    }
}

#[gpui::test]
fn a_click_outside_the_comments_keeps_the_page_and_a_reply_where_they_are(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.reply_in_list();
    let view = page.view();
    let before = scrolled(&view, page.cx);
    assert!(before > px(0.));
    page.click_page();
    assert!(!page.has("comments"));
    assert_eq!(scrolled(&view, page.cx), before);
    assert_eq!(page.in_box(id), Some((REPLY.into(), None)));
}

#[gpui::test]
fn the_comments_own_controls_aren_t_outside_them(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let view = page.view();
    let before = scrolled(&view, page.cx);
    let id = page.reply_in_list();
    page.press("escape");
    page.click("button:Undo");
    assert!(page.has("comments") && page.in_box(id).is_some());
    page.click("next:Next comment");
    assert!(page.has("comments") && page.chosen() != Some(id));
    page.click_comments();
    assert!(!page.has("comments"));
    assert_eq!(
        scrolled(&view, page.cx),
        before,
        "it goes back to where the page was"
    );
}

/// A click on the page focuses it, but one on the window's title bar focuses nothing.
#[gpui::test]
fn the_page_has_the_keyboard_once_the_comments_close(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.reply_in_list();
    let beside = MouseDownEvent::default();
    page.view().update_in(page.cx, |view, window, cx| {
        view.press_outside(&beside, window, cx);
    });
    page.press("?");
    assert!(page.has("key-list"));
}
