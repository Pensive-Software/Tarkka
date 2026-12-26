use gpui::{
    Entity, ListAlignment, Modifiers, ScrollDelta, TestAppContext, VisualTestContext, div, list,
};

use super::*;
use crate::test_support::{px, run_frames};

fn init(cx: &mut App) {
    theme::init(cx);
    declare_scroll_settings(cx);
}

/// A list of a hundred rows, each 20 pixels tall, that glides for the wheel.
struct Rows {
    list: ListState,
    scroll: SmoothScroll<ListState>,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(
                list(self.list.clone(), |_, _, _| {
                    div().h(px(20.)).into_any_element()
                })
                .size_full(),
            )
            .child(self.scroll.wheel_layer_then(cx, |_, _, _| {}))
    }
}

fn rows(cx: &mut TestAppContext) -> (Entity<Rows>, VisualTestContext) {
    cx.update(init);
    let (rows, mut window) = cx.add_window_view(|_, _| {
        let list = ListState::new(100, ListAlignment::Top, px(0.)).measure_all();
        Rows {
            scroll: SmoothScroll::of(list.clone()),
            list,
        }
    });
    let cx = &mut window;
    cx.run_until_parked_with_frame();
    (rows, window)
}

fn wheel(delta: ScrollDelta, cx: &mut VisualTestContext) {
    let position = point(px(10.), px(10.));
    cx.simulate_mouse_move(position, None, Modifiers::none());
    cx.simulate_event(ScrollEvent {
        position,
        delta,
        ..Default::default()
    });
}

fn top(rows: &Entity<Rows>, cx: &mut VisualTestContext) -> Pixels {
    rows.read_with(cx, |rows, _| rows.list.position())
}

#[gpui::test]
fn a_wheel_notch_glides_a_list_and_notches_add_up(cx: &mut TestAppContext) {
    let (rows, ref mut cx) = rows(cx);
    wheel(ScrollDelta::Pixels(point(px(0.), px(-1.))), cx);
    assert_eq!(top(&rows, cx), px(-1.), "a trackpad moves the list at once");

    wheel(ScrollDelta::Lines(point(0., -2.)), cx);
    assert_eq!(
        top(&rows, cx),
        px(-1.),
        "a notch waits a step before moving"
    );
    run_frames(cx, WHEEL_GLIDE / 3);
    let partway = top(&rows, cx);
    wheel(ScrollDelta::Lines(point(0., -2.)), cx);
    run_frames(cx, WHEEL_GLIDE * 2);
    let done = top(&rows, cx);
    let notch = ScrollDelta::Lines(point(0., -2.)).pixel_delta(
        cx.update(|window, _| WHEEL_LINE.to_pixels(window.rem_size())),
        Size::default(),
    );
    assert!(
        px(-1.) > partway && partway > done,
        "{partway:?} then {done:?}"
    );
    assert!(
        (done - (px(-1.) + notch.y * 2.)).abs() < px(0.5),
        "two notches land twice as far: {done:?}"
    );
}

#[gpui::test]
fn notches_past_the_rows_measured_so_far_go_the_whole_way(cx: &mut TestAppContext) {
    cx.update(init);
    // Without measuring every row, the list only knows the rows it has drawn, which reach
    // 200 pixels past the window, as the editor's do.
    let (rows, ref mut cx) = cx.add_window_view(|_, _| {
        let list = ListState::new(1_000, ListAlignment::Top, px(200.));
        Rows {
            scroll: SmoothScroll::of(list.clone()),
            list,
        }
    });
    cx.run_until_parked_with_frame();
    for _ in 0..4 {
        wheel(ScrollDelta::Lines(point(0., -3.)), cx);
    }
    run_frames(cx, WHEEL_GLIDE * 2);
    let notch = cx.update(|window, _| WHEEL_LINE.to_pixels(window.rem_size())) * 3.;
    let top = top(&rows, cx);
    assert!((top + notch * 4.).abs() < px(0.5), "{top:?}");
}

#[gpui::test]
fn moving_the_list_some_other_way_ends_the_glide(cx: &mut TestAppContext) {
    let (rows, ref mut cx) = rows(cx);
    wheel(ScrollDelta::Lines(point(0., -5.)), cx);
    run_frames(cx, WHEEL_GLIDE / 3);
    rows.update(cx, |rows, _| rows.list.set_position(px(-7.)));
    run_frames(cx, WHEEL_GLIDE * 2);
    assert_eq!(top(&rows, cx), px(-7.));
    assert!(rows.read_with(cx, |rows, _| !rows.scroll.is_gliding()));
}

#[gpui::test]
fn without_smooth_scrolling_a_notch_moves_at_once(cx: &mut TestAppContext) {
    let (rows, ref mut cx) = rows(cx);
    cx.update(|_, cx| SMOOTH.set(false, cx));
    wheel(ScrollDelta::Lines(point(0., -2.)), cx);
    assert!(top(&rows, cx) < px(0.));
    assert!(rows.read_with(cx, |rows, _| !rows.scroll.is_gliding()));
}

#[gpui::test]
fn a_glide_stops_at_the_end(cx: &mut TestAppContext) {
    let (rows, ref mut cx) = rows(cx);
    wheel(ScrollDelta::Lines(point(0., -10_000.)), cx);
    run_frames(cx, WHEEL_GLIDE * 2);
    let most = rows.read_with(cx, |rows, _| rows.list.most());
    assert!(most > px(0.));
    assert_eq!(top(&rows, cx), -most);
}
