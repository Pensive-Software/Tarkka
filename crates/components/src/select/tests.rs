use std::{cell::Cell, rc::Rc};

use gpui::{Context, Modifiers, TestAppContext, point, px, size};

use super::*;

/// A select whose menu opens and closes as its owner would keep it.
struct Field {
    open: bool,
    chosen: Rc<Cell<Option<usize>>>,
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.chosen.clone();
        let field = cx.entity().downgrade();
        let set_open = move |open: bool| {
            let field = field.clone();
            move |_: &mut Window, cx: &mut App| {
                field
                    .update(cx, |field, cx| {
                        field.open = open;
                        cx.notify();
                    })
                    .ok();
            }
        };
        div().size_full().child(
            Select::new("days", "1 day")
                .options(["1 day", "7 days", "30 days"], Some(0))
                .opened(self.open.then(Opened::default))
                .on_open(set_open(true))
                .on_close(set_open(false))
                .on_choose(move |index, _, _| chosen.set(Some(index))),
        )
    }
}

#[gpui::test]
fn clicking_opens_the_menu_and_an_option_picks_it(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let chosen = Rc::new(Cell::new(None));
    let (field, ref mut cx) = cx.add_window_view(|_, _| Field {
        open: false,
        chosen: chosen.clone(),
    });
    cx.simulate_resize(size(px(400.), px(300.)));
    // The menu starts 4 px under the 30 px field, and each option is a 30 px row inside its
    // 1 px border and 4 px of padding, so the second option's middle is at 84 px.
    cx.simulate_click(point(px(20.), px(84.)), Modifiers::none());
    assert_eq!(
        chosen.get(),
        None,
        "the menu is closed until the field is clicked"
    );
    cx.simulate_click(point(px(20.), px(14.)), Modifiers::none());
    cx.simulate_click(point(px(20.), px(84.)), Modifiers::none());
    assert_eq!(chosen.get(), Some(1));
    field.read_with(cx, |field, _| assert!(!field.open, "picking left it open"));
}

#[gpui::test]
fn clicking_the_field_while_its_menu_is_open_closes_it(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let (field, ref mut cx) = cx.add_window_view(|_, _| Field {
        open: false,
        chosen: Rc::default(),
    });
    cx.simulate_resize(size(px(400.), px(300.)));
    cx.simulate_click(point(px(20.), px(14.)), Modifiers::none());
    field.read_with(cx, |field, _| assert!(field.open));
    cx.simulate_click(point(px(20.), px(14.)), Modifiers::none());
    field.read_with(cx, |field, _| assert!(!field.open, "it opened again"));
}
