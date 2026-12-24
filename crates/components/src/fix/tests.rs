use gpui::{Context, TestAppContext};

use super::*;
use crate::test_support::px;

/// A fix in a box of its width.
struct Boxed(f32);

impl Render for Boxed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(self.0))
            .child(Fix::new("Run:", ["add ppa:git-core/ppa"]))
    }
}

/// GPUI would fill the first line up to the slash.
#[gpui::test]
fn a_word_with_a_slash_moves_to_the_next_line_whole(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let (fix, cx) = cx.add_window_view(|_, _| Boxed(1000.));
    let bounds = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        let first = cx.debug_bounds("fix:add").expect("drawn");
        (
            first,
            cx.debug_bounds("fix:ppa:git-core/ppa").expect("drawn"),
        )
    };
    let (first, second) = bounds(cx);
    assert_eq!(second.top(), first.top());

    // Too narrow for both words by a few characters.
    let both = second.right() - first.left();
    fix.update(cx, |fix, cx| {
        fix.0 = (both - first.size.width / 2.).as_f32();
        cx.notify();
    });
    let (first, second) = bounds(cx);
    assert_eq!(second.left(), first.left());
    assert_eq!(second.top(), first.bottom());
    assert_eq!(second.size.height, first.size.height);
}
