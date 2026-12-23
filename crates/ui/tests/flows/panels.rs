use gpui::{TestAppContext, point};
use model::fixtures::TARKKA;

use crate::driver::{App, Window, px};

#[gpui::test]
fn dragging_the_panel_edge_resizes_it_and_a_double_click_resets_it(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_changes(TARKKA);
    let start = window.bounds("panel-edge");
    let to = point(start.center().x + px(40.), start.center().y);
    window.drag("panel-edge", to);
    let edge = window.bounds("panel-edge").right();
    assert!(
        (edge - to.x).abs() <= px(1.),
        "the edge isn't where it was let go"
    );

    window.double_click("panel-edge");
    assert_eq!(window.bounds("panel-edge"), start);
}

/// The editor's mode, as its switch marks it: Changes, File or Plain.
fn mode(window: &mut Window) -> &'static str {
    (["Changes", "File", "Plain"].into_iter())
        .find(|mode| window.shows(&format!("selected:{mode}")))
        .expect("the editor's mode switch isn't drawn")
}

/// Opens README.md, which no change touches, from the Files panel.
fn open_readme(window: &mut Window) {
    window.click("rail:Files");
    window.click("row:README.md");
    assert!(window.shows_file("README.md"));
}

#[gpui::test]
fn a_file_opened_from_the_files_panel_shows_plain(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_editor(TARKKA, "palette.rs");
    assert_eq!(mode(&mut window), "Changes");
    open_readme(&mut window);
    assert_eq!(mode(&mut window), "Plain");
}

#[gpui::test]
fn a_file_opened_from_the_files_panel_of_a_new_project_shows_plain(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.click("row:README.md");
    assert!(window.shows_file("README.md"));
    assert_eq!(mode(&mut window), "Plain");
}

#[gpui::test]
fn both_halves_show_the_mode_of_the_shown_panel(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_editor(TARKKA, "palette.rs");
    window.open_in_editor("row.rs");
    window.pick_in_menu("tab:palette.rs", "Split right");
    window.click("rail:Files");
    assert_eq!(mode(&mut window), "Plain");
    window.click("quiet-content");
    assert_eq!(
        mode(&mut window),
        "Plain",
        "the other half kept the Changes panel's mode"
    );
}

#[gpui::test]
fn each_panel_keeps_the_mode_picked_in_it(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open_editor(TARKKA, "palette.rs");
    open_readme(&mut window);
    window.click("segment:File");
    window.click("rail:Changes");
    assert_eq!(mode(&mut window), "Changes");

    window.click("segment:Plain");
    window.click("rail:Files");
    assert_eq!(mode(&mut window), "File");
    window.click("rail:Changes");
    assert_eq!(mode(&mut window), "Plain");
}
