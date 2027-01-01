use gpui::{Modifiers, MouseButton, MouseDownEvent, Pixels, Point, TestAppContext, point, size};
use model::WriteProblem;

use crate::{
    reading::{
        ReadingView,
        comments::CommentId,
        replying::tests::REPLY,
        saving::tests::Shown,
        tests::{number, scrolled, settle},
    },
    test_support::{px, secondary},
};

impl Shown<'_> {
    fn mouse_down(&mut self, at: Point<Pixels>) {
        (self.cx).simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        settle(self.cx);
    }

    fn mouse_up(&mut self, at: Point<Pixels>) {
        (self.cx).simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        settle(self.cx);
    }

    /// Clicks the line under the title row, where nothing takes a click.
    fn click_beside(&mut self) {
        let beside = point(px(500.), px(20.));
        self.mouse_down(beside);
        self.mouse_up(beside);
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
        page.click_beside();
        assert!(!page.has(form));
        page.press(key);
        page.cx.simulate_input("trains");
        page.click_beside();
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
    page.click_beside();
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
    // It came up under the pointer, which hasn't moved.
    let undo = page.cx.debug_bounds("button:Undo").unwrap().center();
    page.mouse_down(undo);
    page.mouse_up(undo);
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

#[gpui::test]
fn the_page_holds_still_until_the_click_is_over(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.cx.simulate_resize(size(px(1800.), px(900.)));
    page.press("m");
    page.forge.fail_writes(Some(WriteProblem::Gone));
    page.press(&secondary("enter"));
    let checks = page.cx.debug_bounds("checks").unwrap();
    page.click("checks");
    assert!(!page.has("merge-form") && page.has("listed-checks"));
    assert!(page.cx.debug_bounds("checks").unwrap().top() > checks.top());
}

#[gpui::test]
fn a_press_outside_a_form_says_nothing_about_the_next_one_in_it(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("r");
    // Dragging the window takes the release.
    page.mouse_down(point(px(500.), px(20.)));
    page.click("review-form");
    assert!(page.has("review-form"));
}

#[gpui::test]
fn lines_dragged_over_up_to_the_comments_get_one(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space");
    let view = page.view();
    let (file, line) = view.read_with(page.cx, |view, _| {
        let pick = view.pick.unwrap();
        (pick.file, pick.from)
    });
    let number = number(file, line, &view, page.cx);
    page.click_comments();
    page.mouse_down(number);
    let list = page.cx.debug_bounds("comments").unwrap().center();
    page.mouse_up(list);
    assert!(!page.has("comments"));
    assert!(
        view.read_with(page.cx, |view, cx| view.written(cx))
            .is_some()
    );
}

#[gpui::test]
fn where_the_step_bar_was_is_outside_the_comments(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let view = page.view();
    page.click_comments();
    let steps = |view: &ReadingView, _: &_| view.comment_list.steps.get().unwrap();
    let steps = view.read_with(page.cx, steps).center();
    view.update(page.cx, |view, cx| view.set_files(Vec::new(), cx));
    settle(page.cx);
    assert!(page.has("comments"));
    page.mouse_down(steps);
    page.mouse_up(steps);
    assert!(!page.has("comments"));
}

/// A click on the page focuses it, but one on the window's title bar focuses nothing.
#[gpui::test]
fn the_page_has_the_keyboard_once_the_comments_close(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.reply_in_list();
    let beside = MouseDownEvent::default();
    page.view().update_in(page.cx, |view, window, cx| {
        view.press(&beside, false, window, cx);
        view.release(window, cx);
    });
    page.press("?");
    assert!(page.has("key-list"));
}
