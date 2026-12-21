use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{Context, Render, TestAppContext, VisualTestContext, div};

use super::*;

/// Draws an empty element through `animation`, and keeps the value it last drew with.
struct Animating {
    animation: Animation,
    drawn: Rc<Cell<f32>>,
}

impl Render for Animating {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let drawn = self.drawn.clone();
        div().animate(
            "animating",
            self.animation.clone(),
            move |element, value| {
                drawn.set(value);
                element
            },
        )
    }
}

/// Opens a window that draws `animation`, and returns the value it last drew with.
fn open(
    animation: Animation,
    reduce_motion: bool,
    cx: &mut TestAppContext,
) -> (Rc<Cell<f32>>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_reduce_motion(reduce_motion));
    let drawn = Rc::new(Cell::new(f32::NAN));
    let (_, cx) = cx.add_window_view(|_, _| Animating {
        animation,
        drawn: drawn.clone(),
    });
    cx.run_until_parked();
    (drawn, cx)
}

/// Moves the executor's clock on by `duration` and draws the frame the animation asked for.
/// Returns how many things had asked for that frame.
fn pass(duration: Duration, cx: &mut VisualTestContext) -> usize {
    cx.executor().advance_clock(duration);
    let asked = cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    asked
}

fn assert_near(drawn: &Cell<f32>, expected: f32) {
    let drawn = drawn.get();
    assert!(
        (drawn - expected).abs() < 1e-4,
        "drew {drawn}, expected {expected}"
    );
}

#[gpui::test]
fn a_one_shot_animation_moves_with_the_executors_clock_and_not_the_real_one(
    cx: &mut TestAppContext,
) {
    let (drawn, cx) = open(Animation::new(Duration::from_millis(200)), false, cx);
    assert_near(&drawn, 0.);

    std::thread::sleep(Duration::from_millis(50));
    pass(Duration::ZERO, cx);
    assert_near(&drawn, 0.);

    pass(Duration::from_millis(50), cx);
    assert_near(&drawn, 0.25);
    pass(Duration::from_millis(500), cx);
    assert_near(&drawn, 1.);
    assert_eq!(
        pass(Duration::from_millis(10), cx),
        0,
        "it stops at its end"
    );
}

#[gpui::test]
fn a_repeating_animation_starts_over_each_turn(cx: &mut TestAppContext) {
    let (drawn, cx) = open(
        Animation::new(Duration::from_millis(200)).repeat(),
        false,
        cx,
    );
    pass(Duration::from_millis(250), cx);
    assert_near(&drawn, 0.25);
    assert_eq!(pass(Duration::ZERO, cx), 1, "it keeps going");
}

#[gpui::test]
fn the_value_drawn_is_eased(cx: &mut TestAppContext) {
    let animation = Animation::new(Duration::from_millis(200)).with_easing(|delta| delta * delta);
    let (drawn, cx) = open(animation, false, cx);
    pass(Duration::from_millis(100), cx);
    assert_near(&drawn, 0.25);
}

#[gpui::test]
fn reduced_motion_draws_a_one_shot_animations_end(cx: &mut TestAppContext) {
    let (drawn, cx) = open(Animation::new(Duration::from_millis(200)), true, cx);
    assert_near(&drawn, 1.);
    assert_eq!(pass(Duration::ZERO, cx), 0);
}

#[gpui::test]
fn reduced_motion_holds_a_repeating_animation_at_its_start(cx: &mut TestAppContext) {
    let animation = Animation::new(Duration::from_millis(200)).repeat();
    let (drawn, cx) = open(animation, true, cx);
    pass(Duration::from_millis(50), cx);
    assert_near(&drawn, 0.);
}
