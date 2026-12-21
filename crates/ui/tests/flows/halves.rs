use gpui::{Pixels, Point, TestAppContext, point};
use model::fixtures::{TARKKA, TARKKA_ROOT};

use crate::driver::{App, Area, Key, Window, px};

/// The first four uncommitted files of the tarkka sample, as their tabs name them. A terminal's
/// tab is named for its shell, zsh in the sample.
const FILES: [&str; 4] = ["palette.rs", "row.rs", "scope.rs", "colors.rs"];

/// The tarkka sample with its first three uncommitted files open, the third shown.
fn three_open(cx: &mut TestAppContext) -> (App, Window) {
    three_open_in(App::new(cx))
}

fn three_open_in(mut app: App) -> (App, Window) {
    let mut window = app.open_changes(TARKKA);
    window.click("row:row.rs");
    window.click("row:scope.rs");
    assert_eq!(halves(&mut window), [&FILES[..3], &[]]);
    (app, window)
}

/// The tabs among the sample's open in the half used last, then in the other half.
fn halves(window: &mut Window) -> [Vec<&'static str>; 2] {
    window.tab_rows(&[FILES[0], FILES[1], FILES[2], FILES[3], "zsh"])
}

/// A way to close the tab it's given.
type CloseTab = fn(&mut Window, &str);

fn close(window: &mut Window, tab: &str) {
    window.click(&format!("close-tab:{tab}"));
}

/// A point `depth` of the way in from the right edge of the half used last, halfway down.
fn right_edge(window: &mut Window, depth: f32) -> Point<Pixels> {
    let content = window.bounds("content");
    point(
        content.right() - content.size.width * depth,
        content.center().y,
    )
}

/// Just inside the left end of the tab row that holds `tab`.
fn start_of_row(window: &mut Window, tab: &str) -> Point<Pixels> {
    let tab = window.bounds(&format!("tab:{tab}"));
    point(tab.left() + px(4.), tab.center().y)
}

#[gpui::test]
fn splitting_moves_the_tab_into_a_new_half_that_s_used(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    assert_eq!(halves(&mut window), [&["scope.rs"][..], &FILES[..2]]);
    assert!(window.shows_file("scope.rs"));
    assert!(
        window.shows("tab-quiet:row.rs"),
        "the half left changed tab"
    );
}

#[gpui::test]
fn a_lone_tab_s_menu_offers_no_split(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    close(&mut window, "palette.rs");
    close(&mut window, "row.rs");
    window.right_click("tab:scope.rs");
    assert!(window.shows("menu-unavailable:Split right"));
    assert!(window.shows("menu-unavailable:Split down"));
}

#[gpui::test]
fn moving_a_half_s_only_tab_joins_the_halves(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    window.pick_in_menu("tab:scope.rs", "Move to the other half");
    assert!(!window.shows("first-half"));
    assert_eq!(halves(&mut window), [&FILES[..3], &[]]);
    assert!(window.shows_file("scope.rs"));
    assert!(window.focus_is_in(Area::Editor));
}

#[gpui::test]
fn a_tab_moves_to_the_other_half_and_shows_there(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    window.pick_in_menu("tab:palette.rs", "Move to the other half");
    assert_eq!(
        halves(&mut window),
        [&["scope.rs", "palette.rs"][..], &["row.rs"]]
    );
    assert!(window.shows_file("palette.rs"));
}

#[gpui::test]
fn closing_the_last_tab_in_a_half_gives_the_other_the_whole_view(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    close(&mut window, "scope.rs");
    assert!(!window.shows("first-half"));
    assert_eq!(halves(&mut window), [&FILES[..2], &[]]);
    assert!(window.shows_file("row.rs"));
}

#[gpui::test]
fn the_focus_goes_to_the_half_left_when_its_own_half_is_joined_away(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    let closes: [(&str, &str, CloseTab); 2] = [
        ("scope.rs", "Close in its menu", |window, tab| {
            window.pick_in_menu(&format!("tab:{tab}"), "Close")
        }),
        ("row.rs", "its x", close),
    ];
    for (tab, closed, close) in closes {
        window.pick_in_menu(&format!("tab:{tab}"), "Split right");
        assert!(window.focus_is_in(Area::Editor));
        close(&mut window, tab);
        assert!(!window.shows("first-half"));
        assert!(
            window.focus_is_in(Area::Editor),
            "closing the half's last tab by {closed} left the focus outside the editor"
        );
    }
}

#[gpui::test]
fn turning_tabs_off_joins_the_halves(cx: &mut TestAppContext) {
    let (mut app, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    app.user_settings("editor.tabs = \"off\"\n");
    assert!(!window.shows("first-half"));
    app.user_settings("editor.tabs = \"per_file\"\n");
    assert_eq!(
        halves(&mut window),
        [&["scope.rs", "palette.rs", "row.rs"][..], &[]]
    );
    assert!(window.shows_file("scope.rs"));
}

/// Types the message for a commit, which takes the staged row.rs and scope.rs and closes their
/// tabs. palette.rs and colors.rs keep unstaged changes.
fn write_message(window: &mut Window) {
    window.click("input:Commit message");
    window.type_text("Take the staged files");
}

#[gpui::test]
fn closing_every_tab_of_the_other_half_keeps_this_one(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:palette.rs", "Split right");
    write_message(&mut window);
    window.press(Key::Commit);
    assert!(!window.shows("first-half"));
    assert_eq!(halves(&mut window), [&["palette.rs"][..], &[]]);
    assert!(window.shows_file("palette.rs"));
}

#[gpui::test]
fn a_terminal_in_the_other_half_shows_there_rather_than_in_a_new_tab(cx: &mut TestAppContext) {
    let (_, mut window) = three_open_in(App::new(cx).with_shell());
    window.click("terminal");
    window.pick_in_menu("tab:zsh", "Split right");
    assert!(
        window.focus_is_in(Area::Terminal),
        "the terminal moved without the focus"
    );

    window.click("quiet-content");
    assert_eq!(halves(&mut window), [&FILES[..3], &["zsh"]]);
    window.click("terminal");
    assert_eq!(halves(&mut window), [&["zsh"][..], &FILES[..3]]);
    assert!(window.shows("tab-shown:zsh"));
}

#[gpui::test]
fn a_file_shows_in_its_half_or_else_in_the_half_used_last(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    window.click("row:palette.rs");
    assert_eq!(halves(&mut window), [&FILES[..2], &["scope.rs"]]);
    assert!(window.shows_file("palette.rs"));

    window.click("row:colors.rs");
    assert_eq!(
        halves(&mut window),
        [&["palette.rs", "row.rs", "colors.rs"][..], &["scope.rs"]]
    );
}

#[gpui::test]
fn a_click_in_the_other_half_uses_it(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    window.click("quiet-content");
    assert_eq!(halves(&mut window), [&FILES[..2], &["scope.rs"]]);
    assert!(window.shows_file("row.rs"));
}

#[gpui::test]
fn the_edge_drags_until_a_half_is_at_its_narrowest(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    let whole = window.bounds("first-half").size.width + window.bounds("second-half").size.width;
    let edge = window.bounds("split-edge").center();

    window.drag("split-edge", point(edge.x - whole, edge.y));
    let narrowest = window.bounds("first-half").size.width;
    assert!(narrowest > whole / 10., "the half collapsed");
    assert!(narrowest < whole / 4.);
    let edge = window.bounds("split-edge").center();
    window.drag("split-edge", point(edge.x - whole, edge.y));
    assert_eq!(window.bounds("first-half").size.width, narrowest);
    let edge = window.bounds("split-edge").center();
    window.drag("split-edge", point(edge.x + px(10.), edge.y));
    assert!(
        window.bounds("first-half").size.width > narrowest,
        "the edge went on past the narrowest, so it doesn't turn back at once"
    );

    let edge = window.bounds("split-edge").center();
    window.drag("split-edge", point(edge.x + whole * 2., edge.y));
    let second = window.bounds("second-half").size.width;
    assert!(
        (second - narrowest).abs() <= px(1.),
        "the halves' least widths differ"
    );
}

#[gpui::test]
fn a_tab_dragged_along_its_row_takes_its_place(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    let past = window.bounds("tab:row.rs");
    window.drag(
        "tab:palette.rs",
        point(past.right() - px(4.), past.center().y),
    );
    assert_eq!(
        halves(&mut window),
        [&["row.rs", "palette.rs", "scope.rs"][..], &[]]
    );
    assert!(window.shows_file("palette.rs"));
}

#[gpui::test]
fn a_tab_dropped_on_an_edge_splits_toward_it(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    let edge = right_edge(&mut window, 0.1);
    window.pick_up("tab:palette.rs");
    window.carry_to(edge);
    assert!(
        window.shows("split-zone"),
        "the half it would make isn't lit"
    );
    window.drop_at(edge);
    assert_eq!(
        halves(&mut window),
        [&["palette.rs"][..], &["row.rs", "scope.rs"]]
    );
    assert!(
        window.bounds("content").left() > edge.x / 2.,
        "the new half is on the right"
    );
    assert!(!window.shows("split-zone"), "the drop zone stayed");
}

#[gpui::test]
fn a_tab_dropped_past_the_band_stays_in_its_row(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    let middle = right_edge(&mut window, 0.5);
    window.drag("tab:palette.rs", middle);
    assert_eq!(halves(&mut window), [&FILES[..3], &[]]);
}

#[gpui::test]
fn a_lone_tab_dropped_on_an_edge_stays_where_it_is(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    close(&mut window, "palette.rs");
    close(&mut window, "row.rs");
    let edge = right_edge(&mut window, 0.1);
    window.pick_up("tab:scope.rs");
    window.carry_to(edge);
    assert!(!window.shows("split-zone"), "it offers to split");
    window.drop_at(edge);
    assert_eq!(halves(&mut window), [&["scope.rs"][..], &[]]);
}

#[gpui::test]
fn a_half_s_only_tab_dragged_into_the_other_row_joins_the_halves(cx: &mut TestAppContext) {
    let (_, mut window) = three_open(cx);
    window.pick_in_menu("tab:scope.rs", "Split right");
    let start = start_of_row(&mut window, "palette.rs");
    window.drag("tab:scope.rs", start);
    assert!(!window.shows("first-half"));
    assert_eq!(
        halves(&mut window),
        [&["scope.rs", "palette.rs", "row.rs"][..], &[]]
    );
}

/// Opens colors.rs as a fourth tab, picks it up, and commits, which closes row.rs and scope.rs
/// while it's held.
fn hold_colors_while_two_close(cx: &mut TestAppContext) -> (App, Window) {
    let (app, mut window) = three_open(cx);
    window.click("row:colors.rs");
    write_message(&mut window);
    window.pick_up("tab:colors.rs");
    window.press(Key::Commit);
    assert!(!window.shows("tab:row.rs") && !window.shows("tab:scope.rs"));
    (app, window)
}

#[gpui::test]
fn the_held_tab_lands_after_others_close_under_it(cx: &mut TestAppContext) {
    let (_, mut window) = hold_colors_while_two_close(cx);
    assert!(
        !window.shows("tab:colors.rs"),
        "the held tab stays out of its row"
    );
    let start = start_of_row(&mut window, "palette.rs");
    window.drop_at(start);
    assert_eq!(halves(&mut window), [&["colors.rs", "palette.rs"][..], &[]]);
}

#[gpui::test]
fn the_held_tab_splits_off_after_others_close_under_it(cx: &mut TestAppContext) {
    let (_, mut window) = hold_colors_while_two_close(cx);
    let edge = right_edge(&mut window, 0.1);
    window.drop_at(edge);
    assert_eq!(halves(&mut window), [&["colors.rs"][..], &["palette.rs"]]);
}

#[gpui::test]
fn a_held_tab_that_closes_lands_nowhere(cx: &mut TestAppContext) {
    let (app, mut window) = three_open(cx);
    write_message(&mut window);
    window.pick_up("tab:scope.rs");
    window.press(Key::Commit);
    assert_eq!(
        app.changes(TARKKA_ROOT).commits[0].title,
        "Take the staged files"
    );
    let start = start_of_row(&mut window, "palette.rs");
    window.drop_at(start);
    assert_eq!(halves(&mut window), [&["palette.rs"][..], &[]]);
}

#[gpui::test]
fn the_focus_goes_to_the_half_left_when_a_stash_empties_its_own_half(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    // README.md has no change, so the stash leaves its tab open.
    window.click("rail:Files");
    window.click("row:README.md");
    window.click("rail:Changes");
    window.pick_in_menu("tab:palette.rs", "Split right");
    window.pick_in_palette("Stash changes");
    assert!(!window.shows("first-half"));
    assert!(window.shows_file("README.md"));
    assert!(window.focus_is_in(Area::Editor));
}
