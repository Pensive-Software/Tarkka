use std::{cell::Cell, rc::Rc};

use gpui::{Context, Modifiers, TestAppContext, point, size};
use markdown::{Block, Document};

use super::*;
use crate::test_support::px;

/// A card that counts its clicks, with a link in its text.
struct Card(Rc<Cell<usize>>);

impl Render for Card {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let document = Document::comment("[timetable](https://example.com/a) for the *pier*");
        let Some(Block::Paragraph(text)) = document.blocks.into_iter().next() else {
            panic!("a paragraph");
        };
        let clicks = self.0.clone();
        div()
            .id("card")
            .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
            .child(Prose::new("text", text))
    }
}

#[gpui::test]
fn a_link_opens_and_keeps_the_click_from_what_it_is_on(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let clicks = Rc::new(Cell::new(0));
    let (_, ref mut cx) = cx.add_window_view(|_, _| Card(clicks.clone()));
    cx.simulate_resize(size(px(400.), px(300.)));
    cx.simulate_click(point(px(150.), px(10.)), Modifiers::none());
    assert_eq!((cx.platform().opened_url(), clicks.get()), (None, 1));
    cx.simulate_click(point(px(10.), px(10.)), Modifiers::none());
    let address = Some("https://example.com/a".to_string());
    assert_eq!((cx.platform().opened_url(), clicks.get()), (address, 1));
}
