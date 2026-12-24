//! The pull request list in the sample project's window, on invented pull requests.

use std::time::Duration;

use components::IconName;
use gpui::{AnyView, App, AppContext, Context, Entity, Window};
use mock::Mock;
use model::{
    PullRequests,
    fixtures::{TARKKA, as_of, pull_requests},
};

use theme::{DensityPreset, Theme};

use super::{
    filter::{By, Filter, Size, State, Value},
    finder::{Finder, Kind, Place},
    hover::Spot,
    look::{GREEN, Look, PURPLE},
    page::{Menu, Page},
    row::RowId,
};
use crate::{mock_window, popover::PopoverHost};

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("pull_requests", "all_open", |window, cx| {
            busy(|_, _, _| {}, window, cx)
        }),
        mock_window::mock("pull_requests", "for_you", |window, cx| {
            busy(|page, _, cx| go(page, Place::ForYou, cx), window, cx)
        }),
        mock_window::mock("pull_requests", "own_filter_changed", |window, cx| {
            busy(
                |page, _, cx| {
                    show_own(page, cx);
                    set(page, Value::State(State::Ready), cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "long_filter_name", |window, cx| {
            busy(
                |page, _, cx| {
                    set(page, Value::Label("From a harbor".into()), cx);
                    set(page, Value::Folder("berths".into()), cx);
                    set(page, Value::Size(Size { from: 3, to: 6 }), cx);
                    page.narrow(|filter| filter.text = "Berths:".into(), cx);
                    page.finder.update(cx, |finder, cx| finder.save(cx));
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "picking_an_icon", |window, cx| {
            busy(
                |page, window, cx| {
                    show_own(page, cx);
                    page.open_popover(Menu::Icon, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "new_filter", |window, cx| {
            busy(
                |page, _, cx| page.finder.update(cx, |finder, cx| finder.start_new(cx)),
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "suggested_filter", |window, cx| {
            busy(
                |page, _, cx| {
                    let quick = page.finder.read(cx).entries(Kind::Suggested);
                    let place = Place::Filter(quick.map(|entry| entry.id).next().unwrap());
                    go(page, place, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "picking_an_author", |window, cx| {
            busy(
                |page, window, cx| page.open_filter(By::Author, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "picking_a_base", |window, cx| {
            busy(
                |page, window, cx| {
                    set(page, Value::Base("main".into()), cx);
                    page.open_filter(By::Base, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "picking_a_size", |window, cx| {
            busy(
                |page, window, cx| {
                    set(page, Value::Size(Size { from: 3, to: 6 }), cx);
                    page.open_filter(By::Size, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "searching", |window, cx| {
            busy(
                |page, _, cx| {
                    (page.search).update(cx, |search, cx| search.set_text("ramp", cx));
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "nothing_matches", |window, cx| {
            busy(
                |page, _, cx| {
                    set(page, Value::Author("vera".into()), cx);
                    set(page, Value::State(State::Conflicts), cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "hovering_a_stack", |window, cx| {
            busy(|page, _, _| hover(page, Spot::Stack, 891), window, cx)
        }),
        // The labels are always there on two lines, so this is on one.
        mock_window::fixed("pull_requests", "hovering_a_title", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            busy(|page, _, _| hover(page, Spot::Title, 904), window, cx)
        }),
        mock_window::mock("pull_requests", "first_read", |window, cx| {
            shown(with_filters(None), |_, _, _| {}, window, cx)
        }),
        mock_window::mock("pull_requests", "cant_reach_github", |window, cx| {
            busy(
                |page, _, cx| {
                    let read = as_of() - Duration::from_secs(2 * 60 * 60);
                    (page.finder).update(cx, |finder, _| finder.lose_connection(read));
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "small_repository", |window, cx| {
            shown(
                Finder::new(Some(pull_requests::small())),
                |_, _, _| {},
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "none_open", |window, cx| {
            let none = PullRequests {
                open: Vec::new(),
                ..pull_requests::small()
            };
            shown(Finder::new(Some(none)), |_, _, _| {}, window, cx)
        }),
        mock_window::fixed("pull_requests", "light", |window, cx| {
            cx.set_global(Theme::tarkka_light());
            busy(|page, _, _| hover(page, Spot::Reviews, 902), window, cx)
        }),
        mock_window::fixed("pull_requests", "narrow", |window, cx| {
            busy(|_, _, _| {}, window, cx)
        })
        .size(980., 720.),
    ]
}

type Setup = fn(&mut Page, &mut Window, &mut Context<Page>);

fn go(page: &mut Page, place: Place, cx: &mut Context<Page>) {
    page.finder.update(cx, |finder, cx| finder.show(place, cx));
}

fn set(page: &mut Page, value: Value, cx: &mut Context<Page>) {
    page.narrow(|filter| filter.set(value), cx);
}

/// Shows the first of the two filters [`busy`] starts with.
fn show_own(page: &mut Page, cx: &mut Context<Page>) {
    let mut own = page.finder.read(cx).entries(Kind::Own);
    let place = Place::Filter(own.next().expect("busy keeps two").id);
    drop(own);
    go(page, place, cx);
}

fn hover(page: &mut Page, spot: fn(RowId) -> Spot, number: usize) {
    page.show_hovered(spot(RowId { group: 0, number }));
}

/// The busy repository's, with two filters the person made.
fn busy(setup: Setup, window: &mut Window, cx: &mut App) -> AnyView {
    let finder = with_filters(Some(pull_requests::busy()));
    shown(finder, setup, window, cx)
}

fn with_filters(pulls: Option<PullRequests>) -> Finder {
    let mut finder = Finder::new(pulls);
    finder.keep(
        "Berths",
        Look::new(IconName::Folder, GREEN),
        Filter::of([Value::Folder("berths".into())]),
    );
    let mut kiosks = Filter::of([Value::State(State::Ready)]);
    kiosks.text = "kiosk:".into();
    finder.keep(
        "Ready for kiosks",
        Look::new(IconName::Rocket, PURPLE),
        kiosks,
    );
    finder
}

fn shown(finder: Finder, setup: Setup, window: &mut Window, cx: &mut App) -> AnyView {
    let finder = cx.new(|_| finder);
    let tarkka = mock_window::tarkka(Some(TARKKA), window, cx);
    let view = tarkka
        .read(cx)
        .project_view()
        .expect("a project is open")
        .clone();
    let page: Entity<Page> = view.update(cx, |view, cx| view.set_pull_requests(finder, cx));
    page.update(cx, |page, cx| {
        setup(page, window, cx);
        cx.notify();
    });
    tarkka.into()
}
