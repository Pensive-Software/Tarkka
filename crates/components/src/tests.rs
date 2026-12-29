use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, Modifiers, ParentElement, Render, Styled,
    TestAppContext, div, point, px,
};

use super::*;

type Control = fn(Rc<Cell<usize>>) -> AnyElement;

/// A clickable row with one control in its top-left corner, like a file row with its ring.
struct Row {
    control: Control,
    control_clicks: Rc<Cell<usize>>,
    row_clicks: Rc<Cell<usize>>,
}

impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row_clicks = self.row_clicks.clone();
        div()
            .id("row")
            .size_full()
            .on_click(move |_, _, _| row_clicks.set(row_clicks.get() + 1))
            .child((self.control)(self.control_clicks.clone()))
    }
}

fn count(clicks: Rc<Cell<usize>>) -> impl Fn(&mut Window, &mut App) + 'static {
    move |_, _| clicks.set(clicks.get() + 1)
}

#[gpui::test]
fn a_control_takes_its_click_from_the_row_around_it(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let controls: [(&str, Control); 7] = [
        ("Button", |clicks| {
            Button::new("control", "Stage")
                .on_click(count(clicks))
                .into_any_element()
        }),
        ("IconButton", |clicks| {
            IconButton::new("control", IconName::Plus)
                .on_click(count(clicks))
                .into_any_element()
        }),
        ("ConfirmButton", |clicks| {
            ConfirmButton::new("control", IconName::Trash2, "Delete?")
                .on_arm(count(clicks))
                .into_any_element()
        }),
        ("StatusRing", |clicks| {
            StatusRing::new("control", RingFill::Empty)
                .on_click(count(clicks))
                .into_any_element()
        }),
        ("RailButton", |clicks| {
            RailButton::new("control", IconName::Bell, "Notices")
                .on_click(count(clicks))
                .into_any_element()
        }),
        ("Stepper", |clicks| {
            let count = count(clicks);
            Stepper::new("control", "7 days")
                .on_step(move |_, window, cx| count(window, cx))
                .into_any_element()
        }),
        ("ListRow", |clicks| {
            let count = count(clicks);
            ListRow::new("control", "src/lib.rs")
                .on_click(move |_, window, cx| count(window, cx))
                .into_any_element()
        }),
    ];
    for (name, control) in controls {
        let control_clicks = Rc::new(Cell::new(0));
        let row_clicks = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| Row {
            control,
            control_clicks: control_clicks.clone(),
            row_clicks: row_clicks.clone(),
        });
        cx.simulate_click(point(px(4.), px(4.)), Modifiers::none());
        assert_eq!(control_clicks.get(), 1, "{name} wasn't clicked");
        assert_eq!(row_clicks.get(), 0, "{name}'s click reached the row");
    }
}

#[gpui::test]
fn a_notice_keeps_its_clicks_from_what_it_is_over(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let notices: [(&str, Control); 2] = [
        ("Toast", |_| {
            Toast::new("notice", Tone::Error, "Fetch failed").into_any_element()
        }),
        ("NoticeList", |_| {
            let row = NoticeRow::new("notice", Tone::Error, "Fetch failed");
            NoticeList::new([row]).into_any_element()
        }),
    ];
    for (name, control) in notices {
        let row_clicks = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| Row {
            control,
            control_clicks: Rc::default(),
            row_clicks: row_clicks.clone(),
        });
        cx.simulate_click(point(px(20.), px(20.)), Modifiers::none());
        assert_eq!(row_clicks.get(), 0, "a click on {name} went through it");
    }
}
