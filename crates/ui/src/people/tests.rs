use std::sync::Arc;

use components::Avatar;
use gpui::{IntoElement, Render, TestAppContext, VisualTestContext, Window, div, prelude::*};
use model::{ForgeProblem, Notices, fixtures::FakeForge};

use super::*;
use crate::test_support::init;

struct Crowd(Vec<SharedString>);

impl Render for Crowd {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(self.0.iter().cloned().map(Avatar::new))
    }
}

fn many(count: usize) -> Vec<SharedString> {
    (0..count).map(|at| format!("vera-{at}").into()).collect()
}

/// Draws an avatar of each of `names`, with the pictures `forge` has.
fn draw<'a>(
    names: Vec<SharedString>,
    forge: &Arc<FakeForge>,
    cx: &'a mut TestAppContext,
) -> (Entity<Crowd>, &'a mut VisualTestContext) {
    init(cx);
    let forge = forge.clone();
    cx.update(|cx| {
        let lists = cx.new(|_| PullRequestLists::new(Some(forge)));
        PullRequestLists::set_global(lists, cx);
    });
    let (crowd, cx) = cx.add_window_view(|_, _| Crowd(names));
    cx.run_until_parked();
    (crowd, cx)
}

fn draw_again(crowd: &Entity<Crowd>, cx: &mut VisualTestContext) {
    crowd.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

/// Asks for the picture of each of `names` as an avatar does, and gives how many are there.
fn find(names: &[SharedString], cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let Pictures(find) = *cx.global::<Pictures>();
        names.iter().filter(|name| find(name, cx).is_some()).count()
    })
}

/// How many people have a picture to draw.
fn loaded(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let people = cx.global::<GlobalPeople>().0.read(cx);
        let faces = people.0.values();
        faces.filter(|it| matches!(it, Face::Loaded(_))).count()
    })
}

#[gpui::test]
fn someone_drawn_twice_is_read_once(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let names = ["vera", "jonas", "vera"].map(SharedString::from);
    let (crowd, cx) = draw(names.into(), &forge, cx);
    draw_again(&crowd, cx);
    let mut pictured = forge.pictured();
    pictured.sort();
    assert_eq!(pictured, ["jonas", "vera"]);
    assert_eq!(loaded(cx), 2);
}

#[gpui::test]
fn only_a_few_load_at_once(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let (_, cx) = draw(Vec::new(), &forge, cx);
    find(&many(30), cx);
    cx.run_until_parked();
    assert_eq!(forge.pictured().len(), AT_ONCE);
}

#[gpui::test]
fn whoever_had_to_wait_loads_with_nothing_else_drawing(cx: &mut TestAppContext) {
    let (_, cx) = draw(many(30), &Arc::new(FakeForge::default()), cx);
    assert_eq!(loaded(cx), 30);
}

#[gpui::test]
fn a_failed_picture_is_tried_again_later_and_never_a_notice(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    forge.fail(Some(ForgeProblem::Offline));
    let (crowd, cx) = draw(many(1), &forge, cx);
    forge.fail(None);
    draw_again(&crowd, cx);
    assert_eq!(forge.pictured().len(), 1);

    cx.executor().advance_clock(TRY_AGAIN);
    draw_again(&crowd, cx);
    assert_eq!(loaded(cx), 1);
    let notices = cx.update(|_, cx| Notices::global(cx).read(cx).held().len());
    assert_eq!(notices, 0);
}

#[gpui::test]
fn whoever_loaded_first_is_let_go_for_someone_new(cx: &mut TestAppContext) {
    let (_, cx) = draw(Vec::new(), &Arc::new(FakeForge::default()), cx);
    let names = many(MOST + AT_ONCE);
    for some in names.chunks(AT_ONCE) {
        find(some, cx);
        cx.run_until_parked();
    }
    assert_eq!(loaded(cx), MOST);
    assert_eq!(find(&names[..1], cx), 0);
    assert_eq!(find(&names[MOST..], cx), AT_ONCE);
}
