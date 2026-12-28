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

/// Opens a window with an avatar of each of `names`, whose pictures come from `forge`.
fn open_avatars<'a>(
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

/// Asks for the picture of each of `names` the way an avatar does, and counts those that have loaded.
fn ask_for(names: &[SharedString], cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let Pictures(find) = *cx.global::<Pictures>();
        names.iter().filter(|name| find(name, cx).is_some()).count()
    })
}

fn loaded_count(cx: &mut VisualTestContext) -> usize {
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
    let (crowd, cx) = open_avatars(names.into(), &forge, cx);
    draw_again(&crowd, cx);
    let mut pictures_read = forge.pictures_read();
    pictures_read.sort();
    assert_eq!(pictures_read, ["jonas", "vera"]);
    assert_eq!(loaded_count(cx), 2);
}

#[gpui::test]
fn only_a_few_load_at_once(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let (_, cx) = open_avatars(Vec::new(), &forge, cx);
    ask_for(&many(30), cx);
    cx.run_until_parked();
    assert_eq!(forge.pictures_read().len(), LOADING_AT_ONCE);
}

#[gpui::test]
fn more_people_than_load_at_once_all_get_their_picture(cx: &mut TestAppContext) {
    let (_, cx) = open_avatars(many(30), &Arc::new(FakeForge::default()), cx);
    assert_eq!(loaded_count(cx), 30);
}

#[gpui::test]
fn a_failed_picture_is_tried_again_later_and_never_a_notice(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    forge.fail(Some(ForgeProblem::Offline));
    let (crowd, cx) = open_avatars(many(1), &forge, cx);
    forge.fail(None);
    draw_again(&crowd, cx);
    assert_eq!(forge.pictures_read().len(), 1);

    cx.executor().advance_clock(TRY_AGAIN_AFTER);
    draw_again(&crowd, cx);
    assert_eq!(loaded_count(cx), 1);
    let notices = cx.update(|_, cx| Notices::global(cx).read(cx).held().len());
    assert_eq!(notices, 0);
}

#[gpui::test]
fn the_oldest_picture_is_dropped_when_there_are_too_many(cx: &mut TestAppContext) {
    let (_, cx) = open_avatars(Vec::new(), &Arc::new(FakeForge::default()), cx);
    let names = many(MOST_KEPT + LOADING_AT_ONCE);
    for some in names.chunks(LOADING_AT_ONCE) {
        ask_for(some, cx);
        cx.run_until_parked();
    }
    assert_eq!(loaded_count(cx), MOST_KEPT);
    assert_eq!(ask_for(&names[..1], cx), 0);
    assert_eq!(ask_for(&names[MOST_KEPT..], cx), LOADING_AT_ONCE);
}
