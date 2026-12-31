//! The pull request list in the sample project's window, on invented pull requests.

use std::{sync::Arc, time::Duration};

use components::IconName;
use gpui::{AnyView, App, AppContext, Context, Entity, Focusable, Window, div, prelude::*};
use mock::Mock;
use model::{
    ForgeCli, ForgeProblem, PullRequestList, PullRequestLists, PullRequests, TokenSource, Unread,
    fixtures::{FakeForge, TARKKA, as_of, just_read, pull_requests},
};

use theme::{DensityPreset, Dp, Theme, dp};

use super::{
    filter::{By, Filter, Reviewed, Size, State, Value},
    finder::{Finder, Kind, Place},
    hover::Spot,
    look::{BLUE, GREEN, Look, ORANGE},
    page::{Menu, Page},
    row::RowId,
};
use crate::{
    mock_window,
    popover::PopoverHost,
    root::Tarkka,
    sign_in::{Ask, Step},
};

/// Its index in `look::COLORS`.
const PURPLE: usize = 6;
/// How wide the filters are beside the website's list.
const FILTERS: Dp = dp(250.);
/// How many are read in the mocks of a list that's being read.
const READ: usize = 50;

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::website("inbox", inbox),
        mock_window::website("app", |window, cx| {
            ferry(|page, _, cx| go(page, Place::ForYou, cx), window, cx)
        }),
        mock_window::mock("pull_requests", "all_open", |window, cx| {
            busy(|_, _, _| {}, window, cx)
        }),
        mock_window::mock("pull_requests", "pictures", |window, cx| {
            crate::people::init(cx);
            busy(|_, _, cx| set_forge(cx), window, cx)
        }),
        mock_window::mock("pull_requests", "for_you", |window, cx| {
            busy(|page, _, cx| go(page, Place::ForYou, cx), window, cx)
        }),
        mock_window::mock("pull_requests", "one_open", |window, cx| {
            busy(
                |page, window, cx| {
                    show_first(page, Kind::Own, cx);
                    set_forge(cx);
                    page.open(906, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "own_filter_changed", |window, cx| {
            busy(
                |page, _, cx| {
                    show_first(page, Kind::Own, cx);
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
                    show_first(page, Kind::Own, cx);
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
                |page, _, cx| show_first(page, Kind::Suggested, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "suggested_filter_changed", |window, cx| {
            busy(
                |page, _, cx| {
                    show_first(page, Kind::Suggested, cx);
                    set(page, Value::Folder("berths".into()), cx);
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
                |page, _, cx| page.narrow(|filter| filter.text = "ramp".into(), cx),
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
            with_filters(PullRequestList::asked(), |_, _, _| {}, window, cx)
        }),
        mock_window::mock("pull_requests", "loading", |window, cx| {
            loading(|_, _, _| {}, window, cx)
        }),
        mock_window::mock("pull_requests", "loading_a_filter", |window, cx| {
            loading(|page, _, cx| show_first(page, Kind::Own, cx), window, cx)
        }),
        mock_window::mock("pull_requests", "nothing_matches_yet", |window, cx| {
            loading(
                |page, _, cx| {
                    set(page, Value::Author("vera".into()), cx);
                    set(page, Value::State(State::Conflicts), cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "picking_while_loading", |window, cx| {
            loading(
                |page, window, cx| page.open_filter(By::Author, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "for_you_loading", |window, cx| {
            loading(|page, _, cx| go(page, Place::ForYou, cx), window, cx)
        }),
        mock_window::mock("pull_requests", "lost_partway", |window, cx| {
            let list = PullRequestList::partly_read(pull_requests::busy(), READ);
            let lost = list.stopped(Unread::Problem(ForgeProblem::Offline));
            with_filters(lost, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("pull_requests", "reading_again", |window, cx| {
            let list = PullRequestList::read_whole(pull_requests::busy(), as_of());
            with_filters(list.asked_again(), |_, _, _| {}, window, cx)
        }),
        mock_window::mock("pull_requests", "cant_reach_github", |window, cx| {
            let read = as_of() - Duration::from_secs(2 * 60 * 60);
            let list = PullRequestList::read_whole(pull_requests::busy(), read);
            let lost = list.stopped(Unread::Problem(ForgeProblem::Offline));
            with_filters(lost, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("pull_requests", "limited_with_a_list", |window, cx| {
            let list = PullRequestList::read_whole(pull_requests::busy(), as_of());
            with_filters(
                list.stopped(limited(Some("vera"))),
                |_, _, _| {},
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "limited_partway", |window, cx| {
            let list = PullRequestList::partly_read(pull_requests::busy(), READ);
            with_filters(
                list.stopped(limited(Some("vera"))),
                |_, _, _| {},
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "not_on_github", |window, cx| {
            unread(Unread::NotOnForge, window, cx)
        }),
        mock_window::mock("pull_requests", "sign_in", |window, cx| {
            let cli = ForgeCli::Installed;
            unread(Unread::Problem(ForgeProblem::NoToken { cli }), window, cx)
        }),
        mock_window::mock("pull_requests", "install_gh", |window, cx| {
            let install = Some("brew install gh");
            let cli = ForgeCli::Missing { install };
            unread(Unread::Problem(ForgeProblem::NoToken { cli }), window, cx)
        }),
        mock_window::mock("pull_requests", "install_gh_from_its_site", |window, cx| {
            let cli = ForgeCli::Missing { install: None };
            unread(Unread::Problem(ForgeProblem::NoToken { cli }), window, cx)
        }),
        mock_window::mock("pull_requests", "update_gh", |window, cx| {
            let cli = ForgeCli::Outdated {
                needs: "2.17",
                update: Some("brew upgrade gh"),
            };
            unread(Unread::Problem(ForgeProblem::NoToken { cli }), window, cx)
        }),
        mock_window::mock("pull_requests", "variable_refused", |window, cx| {
            let token = TokenSource::Variable("GH_TOKEN");
            unread(Unread::Problem(ForgeProblem::Refused { token }), window, cx)
        }),
        mock_window::mock("pull_requests", "sign_in_refused", |window, cx| {
            let token = TokenSource::Cli;
            unread(Unread::Problem(ForgeProblem::Refused { token }), window, cx)
        }),
        mock_window::mock("pull_requests", "hidden", |window, cx| {
            let (me, token) = ("vera".into(), TokenSource::Cli);
            unread(
                Unread::Problem(ForgeProblem::Hidden { me, token }),
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "variable_hidden", |window, cx| {
            let (me, token) = ("vera".into(), TokenSource::Variable("GH_TOKEN"));
            unread(
                Unread::Problem(ForgeProblem::Hidden { me, token }),
                window,
                cx,
            )
        }),
        mock_window::mock("pull_requests", "unknown_failure", |window, cx| {
            let why = "couldn't start `gh`: Bad CPU type in executable (os error 86)";
            unread(Unread::Failed(why.into()), window, cx)
        }),
        mock_window::mock("pull_requests", "signing_in", |window, cx| {
            stepping(SIGN_IN, "", Ask::GoBack, window, cx)
        }),
        mock_window::mock("pull_requests", "sign_in_terminal", |window, cx| {
            stepping(SIGN_IN, "", Ask::ShowTerminal, window, cx)
        }),
        mock_window::mock("pull_requests", "signed_in_terminal", |window, cx| {
            stepping(SIGN_IN, "\r", Ask::ShowTerminal, window, cx)
        }),
        mock_window::mock("pull_requests", "sign_in_failed", |window, cx| {
            stepping(SIGN_IN, "\x03", Ask::ShowTerminal, window, cx)
        }),
        mock_window::mock("pull_requests", "installed_terminal", |window, cx| {
            let install = Step::Install("brew install gh");
            stepping(install, "", Ask::ShowTerminal, window, cx)
        }),
        mock_window::mock("pull_requests", "limited", |window, cx| {
            unread(limited(Some("vera")), window, cx)
        }),
        mock_window::mock("pull_requests", "too_many_requests", |window, cx| {
            unread(limited(None), window, cx)
        }),
        mock_window::mock("pull_requests", "offline", |window, cx| {
            unread(Unread::Problem(ForgeProblem::Offline), window, cx)
        }),
        mock_window::mock("pull_requests", "small_repository", |window, cx| {
            unfiltered(pull_requests::small(), window, cx)
        }),
        mock_window::mock("pull_requests", "none_open", |window, cx| {
            let mut none = pull_requests::small();
            none.open.clear();
            unfiltered(none, window, cx)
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

fn limited(me: Option<&'static str>) -> Unread {
    Unread::Problem(ForgeProblem::RateLimited {
        until: as_of() + Duration::from_secs(23 * 60),
        me: me.map(Into::into),
    })
}

/// The ferry company's, where the person has made three filters.
fn ferry(setup: Setup, window: &mut Window, cx: &mut App) -> AnyView {
    website_demo::set_forge(cx);
    let list = just_read(website_demo::open(), cx);
    let finder = cx.new(|cx| {
        let mut finder = Finder::new(list, None, cx);
        finder.keep(
            "Ready to merge",
            Look::new(IconName::Rocket, GREEN),
            Filter::of([
                Value::State(State::Ready),
                Value::Review(Reviewed::Approved),
            ]),
        );
        finder.keep(
            "Breaking changes",
            Look::new(IconName::Flame, ORANGE),
            Filter::of([Value::Label("Breaking".into())]),
        );
        finder.keep(
            "Berths",
            Look::new(IconName::Folder, BLUE),
            Filter::of([Value::Folder("berths".into())]),
        );
        finder
    });
    let tarkka = mock_window::tarkka_on(
        website_demo::projects(cx),
        Some(website_demo::FERRY),
        window,
        cx,
    );
    shown_in(tarkka, finder, setup, window, cx)
}

/// The filters and what they find, or the pull request opened from there. Neither leads to the rest
/// of the app.
fn inbox(window: &mut Window, cx: &mut App) -> AnyView {
    let tarkka = ferry(|page, _, cx| go(page, Place::ForYou, cx), window, cx);
    let tarkka = tarkka.downcast::<Tarkka>().expect("it is one");
    let view = tarkka
        .read(cx)
        .project_view()
        .expect("a project is open")
        .clone();
    let (filters, page) = view.read(cx).pull_request_list().expect("it was just set");
    let mut focused = None;
    let follow = window.observe(&view, cx, move |view, window, cx| {
        let open = view.read(cx).open_pull();
        if let Some(open) = open.as_ref().filter(|open| focused.as_ref() != Some(*open)) {
            window.focus(&open.focus_handle(cx), cx);
        }
        focused = open;
    });
    follow.detach();
    let draw = move |cx: &App| {
        // The window opens what's clicked, so it stays for as long.
        let _ = &tarkka;
        let shown = div().flex().size_full();
        match view.read(cx).open_pull() {
            Some(open) => shown.child(open),
            None => shown
                .child(div().flex().flex_none().w(FILTERS).child(filters.clone()))
                .child(page.clone()),
        }
        .into_any_element()
    };
    mock_window::alone(draw, cx)
}

/// Nothing of the list was read, because of `unread`.
fn unread(unread: Unread, window: &mut Window, cx: &mut App) -> AnyView {
    mock_window::set_terminals(cx);
    let list = PullRequestList::unread_of("gitlab.com/harborline/ferry", unread);
    with_filters(list, |_, _, _| {}, window, cx)
}

const SIGN_IN: Step = Step::SignIn("gh auth login");

/// `step` ran in a terminal, where `typed` was typed, and then `ask` was asked for.
fn stepping(
    step: Step,
    typed: &'static str,
    ask: Ask,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let cli = ForgeCli::Installed;
    let tarkka = unread(Unread::Problem(ForgeProblem::NoToken { cli }), window, cx);
    let tarkka = tarkka.downcast::<Tarkka>().expect("it is one");
    let view = tarkka.read(cx).project_view();
    view.expect("a project is open").update(cx, |view, cx| {
        view.run_and_ask(step, typed, ask, window, cx)
    });
    tarkka.into()
}

type Setup = fn(&mut Page, &mut Window, &mut Context<Page>);

fn go(page: &mut Page, place: Place, cx: &mut Context<Page>) {
    page.finder.update(cx, |finder, cx| finder.show(place, cx));
}

fn set(page: &mut Page, value: Value, cx: &mut Context<Page>) {
    page.narrow(|filter| filter.set(value), cx);
}

fn show_first(page: &mut Page, kind: Kind, cx: &mut Context<Page>) {
    let first = page.finder.read(cx).entries(kind).next().map(|it| it.id);
    go(page, Place::Filter(first.expect("there is one")), cx);
}

fn hover(page: &mut Page, spot: fn(RowId) -> Spot, number: usize) {
    page.show_hovered(spot(RowId { group: 0, number }));
}

fn unfiltered(pulls: PullRequests, window: &mut Window, cx: &mut App) -> AnyView {
    let list = just_read(pulls, cx);
    let finder = cx.new(|cx| Finder::new(list, None, cx));
    shown(finder, |_, _, _| {}, window, cx)
}

fn busy(setup: Setup, window: &mut Window, cx: &mut App) -> AnyView {
    let list = PullRequestList::read_whole(pull_requests::busy(), as_of());
    with_filters(list, setup, window, cx)
}

fn set_forge(cx: &mut App) {
    let forge = Arc::new(FakeForge::default());
    let lists = cx.new(|_| PullRequestLists::new(Some(forge)));
    PullRequestLists::set_global(lists, cx);
}

fn loading(setup: Setup, window: &mut Window, cx: &mut App) -> AnyView {
    let list = PullRequestList::partly_read(pull_requests::busy(), READ);
    with_filters(list, setup, window, cx)
}

/// The person has made two filters.
fn with_filters(list: PullRequestList, setup: Setup, window: &mut Window, cx: &mut App) -> AnyView {
    let list = cx.new(|_| list);
    let finder = cx.new(|cx| filtered(Finder::new(list, None, cx)));
    shown(finder, setup, window, cx)
}

fn filtered(mut finder: Finder) -> Finder {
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

fn shown(finder: Entity<Finder>, setup: Setup, window: &mut Window, cx: &mut App) -> AnyView {
    let tarkka = mock_window::tarkka(Some(TARKKA), window, cx);
    shown_in(tarkka, finder, setup, window, cx)
}

fn shown_in(
    tarkka: Entity<Tarkka>,
    finder: Entity<Finder>,
    setup: Setup,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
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
