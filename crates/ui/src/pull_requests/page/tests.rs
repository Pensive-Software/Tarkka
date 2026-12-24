use gpui::{Modifiers, ScrollDelta, TestAppContext, VisualTestContext, point};
use model::fixtures::{self, pull_requests::busy};

use super::*;
use crate::{
    pull_requests::{
        columns::Column,
        filter::{Size, State, Value},
        finder::Kind,
    },
    test_support::{click, init, run_frames},
};

fn page(cx: &mut TestAppContext) -> (Entity<Page>, &mut VisualTestContext) {
    init(cx);
    let projects = cx.update(|cx| {
        let projects = fixtures::projects(cx);
        cx.new(|_| projects)
    });
    let finder = cx.new(|_| Finder::new(Some(busy())));
    let (page, cx) = cx.add_window_view(|_, cx| Page::new(finder, projects, cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (page, cx)
}

fn press(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("no {selector}"));
    click(cx, bounds.center());
    cx.run_until_parked();
}

fn filter(page: &Entity<Page>, cx: &mut VisualTestContext) -> super::super::filter::Filter {
    page.read_with(cx, |page, cx| {
        page.finder.read(cx).filter().unwrap().clone()
    })
}

fn search(page: &Entity<Page>, text: &'static str, cx: &mut VisualTestContext) {
    page.update(cx, |page, cx| {
        page.search
            .update(cx, |search, cx| search.set_text(text, cx))
    });
    cx.run_until_parked();
}

#[gpui::test]
fn typing_in_a_menu_narrows_it_and_a_click_picks(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    press(cx, "filter:Author");
    cx.simulate_input("piot");
    assert!(
        cx.debug_bounds("menu-item:leif").is_none(),
        "it isn't narrowed"
    );
    press(cx, "menu-item:piotr");
    let author = Value::Author("piotr".into());
    assert_eq!(filter(&page, cx).value(By::Author), Some(&author));
    assert!(
        cx.debug_bounds("menu-item:piotr").is_none(),
        "it's still open"
    );
}

#[gpui::test]
fn a_menu_with_no_room_leaves_its_button_in_sight_and_scrolls(cx: &mut TestAppContext) {
    use gpui::size;
    let (page, cx) = page(cx);
    let rem = cx.update(|window, _| window.rem_size());
    let last = page.read_with(cx, |page, cx| {
        let authors = Value::choices(By::Author, page.finder.read(cx).open());
        authors[9].clone()
    });
    let item: &'static str = format!("menu-item:{}", last.label()).leak();
    // More room under the button, then more over it.
    for height in [270., 200.] {
        cx.simulate_resize(size(dp(480.), dp(height)).map(|side| side.to_pixels(rem)));
        press(cx, "filter:Author");
        let button = cx.debug_bounds("filter:Author").unwrap();
        let menu = cx.debug_bounds("menu").unwrap();
        let window = cx.update(|window, _| window.viewport_size());
        assert!(menu.top() >= Pixels::ZERO && menu.bottom() <= window.height);
        assert!(!menu.intersects(&button), "it covers its button");
        cx.simulate_event(ScrollEvent {
            position: menu.center(),
            delta: ScrollDelta::Lines(point(0., -50.)),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        press(cx, item);
        assert_eq!(filter(&page, cx).value(By::Author), Some(&last));
        press(cx, "clear:Author");
    }
}

#[gpui::test]
fn a_menu_over_its_button_stays_there_while_finding_in_it(cx: &mut TestAppContext) {
    use gpui::size;
    let (_, cx) = page(cx);
    let rem = cx.update(|window, _| window.rem_size());
    cx.simulate_resize(size(dp(480.), dp(220.)).map(|side| side.to_pixels(rem)));
    press(cx, "filter:Author");
    cx.simulate_input("piot");
    let button = cx.debug_bounds("filter:Author").unwrap();
    let menu = cx.debug_bounds("menu").unwrap();
    let room = cx.update(|window, _| window.viewport_size().height) - button.bottom();
    assert!(menu.size.height < room, "it doesn't fit under yet");
    assert!(menu.bottom() <= button.top(), "it moved under");
}

#[gpui::test]
fn enter_in_a_menu_picks_the_first_it_finds(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    press(cx, "filter:Author");
    cx.simulate_keystrokes("enter");
    assert!(filter(&page, cx).is_empty(), "nothing was typed yet");
    cx.simulate_input("piot");
    cx.simulate_keystrokes("enter");
    let author = Value::Author("piotr".into());
    assert_eq!(filter(&page, cx).value(By::Author), Some(&author));
    assert!(
        cx.debug_bounds("menu-item:piotr").is_none(),
        "it's still open"
    );
}

#[gpui::test]
fn a_filter_that_cant_narrow_shows_only_while_its_set(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    assert!(cx.debug_bounds("filter:Base").is_some());
    page.update(cx, |page, cx| {
        let mut pulls = busy();
        for pull in &mut pulls.open {
            pull.base = "main".into();
            pull.labels.clear();
        }
        page.finder.update(cx, |finder, cx| {
            *finder = Finder::new(Some(pulls));
            finder.change(|filter| filter.set(Value::Base("main".into())), cx);
            finder.change(|filter| filter.set(Value::Label("Bug".into())), cx);
        })
    });
    cx.run_until_parked();
    for (filter, clear) in [
        ("filter:Base", "clear:Base"),
        ("filter:Label", "clear:Label"),
    ] {
        press(cx, clear);
        assert!(cx.debug_bounds(filter).is_none(), "{filter} still shows");
    }
    assert!(filter(&page, cx).is_empty());
}

#[gpui::test]
fn picking_again_or_clearing_unsets_a_filter(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    press(cx, "filter:State");
    press(cx, "menu-item:Draft");
    assert_eq!(
        filter(&page, cx).value(By::State),
        Some(&Value::State(State::Draft))
    );
    press(cx, "filter:State");
    press(cx, "menu-item:Draft");
    assert!(filter(&page, cx).is_empty());
    press(cx, "filter:State");
    press(cx, "menu-item:Draft");
    press(cx, "clear:State");
    assert!(filter(&page, cx).is_empty());
    assert!(
        cx.debug_bounds("menu-item:Draft").is_none(),
        "clearing opened it"
    );
}

#[gpui::test]
fn dragging_across_the_sizes_sets_a_range_and_leaves_the_menu_open(cx: &mut TestAppContext) {
    use gpui::MouseButton;
    let (page, cx) = page(cx);
    press(cx, "filter:Size");
    let slider = cx.debug_bounds("slider:size").unwrap();
    let at = |part: f32| point(slider.left() + slider.size.width * part, slider.center().y);
    cx.simulate_mouse_move(at(0.2), None, Modifiers::none());
    cx.simulate_mouse_down(at(0.2), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(0.25), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(0.4), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at(0.4), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let size = filter(&page, cx).size().unwrap();
    assert_eq!((size.from, size.to), (4, 10));
    assert!(cx.debug_bounds("slider:size").is_some(), "it closed");
}

#[gpui::test]
fn the_reviews_stay_while_the_pointer_crosses_onto_them(cx: &mut TestAppContext) {
    let (_, cx) = page(cx);
    let cell = cx.debug_bounds("reviews:902").unwrap();
    cx.simulate_mouse_move(cell.center(), None, Modifiers::none());
    cx.run_until_parked();
    let reviewer = cx.debug_bounds("reviewer:noor").expect("no reviews");
    cx.simulate_mouse_move(reviewer.center(), None, Modifiers::none());
    run_frames(cx, std::time::Duration::from_millis(400));
    assert!(cx.debug_bounds("reviewer:noor").is_some(), "they closed");
    let title = cx.debug_bounds("title:913").unwrap();
    cx.simulate_mouse_move(title.center(), None, Modifiers::none());
    run_frames(cx, std::time::Duration::from_millis(400));
    assert!(cx.debug_bounds("reviewer:noor").is_none(), "they stayed");
}

#[gpui::test]
fn scrolling_either_list_closes_the_reviews(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    for place in [Place::All, Place::ForYou] {
        page.update(cx, |page, cx| {
            page.finder.update(cx, |finder, cx| finder.show(place, cx))
        });
        cx.run_until_parked();
        let cell = cx.debug_bounds("reviews:902").unwrap().center();
        cx.simulate_mouse_move(cell, None, Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("reviewer:noor").is_some(), "{place:?}");
        cx.simulate_event(ScrollEvent {
            position: cell,
            delta: ScrollDelta::Lines(point(0., -1.)),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("reviewer:noor").is_none(), "{place:?}");
    }
}

#[gpui::test]
fn the_fields_follow_what_shows(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    search(&page, "ramp", cx);
    let finder = page.read_with(cx, |page, _| page.finder.clone());
    finder.update(cx, |finder, cx| finder.save(cx));
    let (search, name) = page.read_with(cx, |page, cx| {
        let text = |field: &Entity<TextInput>| field.read(cx).text().clone();
        (text(&page.search), text(&page.name))
    });
    assert_eq!((search.as_ref(), name.as_ref()), ("ramp", "ramp"));
    finder.update(cx, |finder, cx| finder.show(Place::All, cx));
    page.read_with(cx, |page, cx| assert_eq!(page.search.read(cx).text(), ""));
}

#[gpui::test]
fn clicking_a_save_button_twice_keeps_the_filter(cx: &mut TestAppContext) {
    use gpui::{MouseButton, MouseDownEvent, size};
    let (page, cx) = page(cx);
    let rem = cx.update(|window, _| window.rem_size());
    let finder = page.read_with(cx, |page, _| page.finder.clone());
    type Start = fn(&mut Finder, &mut Context<Finder>);
    let starts: [(&str, Start); 4] = [
        ("button:Save as filter", |_, _| {}),
        ("button:Save", |finder, cx| finder.start_new(cx)),
        ("button:Save", |finder, cx| {
            finder.start_new(cx);
            finder.save(cx);
        }),
        ("button:Keep this filter", |finder, cx| {
            let suggested = finder.entries(Kind::Suggested).next().unwrap().id;
            finder.show(Place::Filter(suggested), cx);
        }),
    ];
    for (button, start) in starts {
        for width in (180..1200).step_by(40) {
            cx.simulate_resize(size(dp(width as f32), dp(700.)).map(|side| side.to_pixels(rem)));
            for part in [0.05, 0.95] {
                finder.update(cx, |finder, cx| {
                    *finder = Finder::new(Some(busy()));
                    start(finder, cx);
                    // A filter is named after these, and what follows a long name is further right.
                    for value in [
                        Value::State(State::Conflicts),
                        Value::Folder("berths".into()),
                        Value::Size(Size { from: 3, to: 6 }),
                    ] {
                        finder.change(|filter| filter.set(value), cx);
                    }
                });
                cx.run_until_parked();
                let save = cx.debug_bounds(button).expect(button);
                let at = point(save.left() + save.size.width * part, save.center().y);
                for clicks in 1..=2 {
                    // In the narrowest pages Delete can be there, and only a slower click takes it.
                    let click_count = if width < 240 { clicks } else { 1 };
                    cx.simulate_mouse_move(at, None, Modifiers::none());
                    cx.simulate_event(MouseDownEvent {
                        position: at,
                        button: MouseButton::Left,
                        click_count,
                        ..MouseDownEvent::default()
                    });
                    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
                    cx.run_until_parked();
                    let kept = finder.read_with(cx, |finder, _| finder.entries(Kind::Own).count());
                    assert_eq!(kept, 1, "{button}, {width} wide, after {clicks} clicks");
                }
            }
        }
    }
}

#[gpui::test]
fn searching_leaves_the_list_where_it_was(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    let top = |cx: &mut VisualTestContext| cx.debug_bounds("filter:State").unwrap().top();
    let before = top(cx);
    search(&page, "ramp", cx);
    assert_eq!(top(cx), before);
}

#[gpui::test]
fn a_row_searched_away_comes_back_without_what_it_showed(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    let cell = cx.debug_bounds("reviews:902").unwrap();
    cx.simulate_mouse_move(cell.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("reviewer:noor").is_some());
    search(&page, "ramp", cx);
    let bar = cx.debug_bounds("filter:State").unwrap();
    cx.simulate_mouse_move(bar.center(), None, Modifiers::none());
    search(&page, "", cx);
    assert!(cx.debug_bounds("reviewer:noor").is_none());
    page.read_with(cx, |page, _| assert_eq!(page.hovered_row, None));
}

#[gpui::test]
fn a_list_starts_at_its_top_once_it_lists_something_else(cx: &mut TestAppContext) {
    let (page, cx) = page(cx);
    let top = |cx: &mut VisualTestContext| {
        page.read_with(cx, |page, _| {
            page.lists[&Place::All].glide.handle().offset().y
        })
    };
    let scroll = |cx: &mut VisualTestContext| {
        let rows = cx.debug_bounds("pull:913").unwrap().size.height * -20.;
        page.update(cx, |page, _| page.lists[&Place::All].glide.jump_to(rows));
        assert_eq!(top(cx), rows);
    };
    scroll(cx);
    page.update(cx, |page, cx| page.finder.update(cx, |_, cx| cx.notify()));
    cx.run_until_parked();
    assert_ne!(top(cx), Pixels::ZERO, "it lists the same");
    search(&page, "a", cx);
    assert_eq!(top(cx), Pixels::ZERO);
    search(&page, "", cx);
    scroll(cx);
    page.update(cx, |page, cx| page.sort_by(Sort::Lines, cx));
    assert_eq!(top(cx), Pixels::ZERO);
}

#[gpui::test]
fn a_column_stops_widening_once_the_title_is_at_its_narrowest(cx: &mut TestAppContext) {
    use gpui::{MouseButton, size};
    let (page, cx) = page(cx);
    let rem = cx.update(|window, _| window.rem_size());
    cx.simulate_resize(size(dp(700.), dp(600.)).map(|side| side.to_pixels(rem)));
    cx.run_until_parked();
    let edge = cx.debug_bounds("Lines-0").unwrap().center();
    let width = |cx: &mut VisualTestContext| {
        page.read_with(cx, |page, _| page.columns.width(Column::Lines))
    };
    let before = width(cx);
    cx.simulate_mouse_move(edge, None, Modifiers::none());
    cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
    let mut widths = Vec::new();
    for past in [5., 10., 100., 101., 102.] {
        let to = point(edge.x - dp(past).to_pixels(rem), edge.y);
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        widths.push(width(cx));
    }
    assert!(widths[1] > before, "{widths:?}");
    assert!(
        widths[2..].iter().all(|&wide| wide == widths[2]),
        "{widths:?}"
    );
}
