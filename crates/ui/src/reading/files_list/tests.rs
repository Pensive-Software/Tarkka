use gpui::{Entity, TestAppContext, VisualTestContext, point};
use model::fixtures::reading;
use settings::Scope;
use theme::ActiveTheme;

use crate::{
    changed_files::FileLayout,
    reading::{
        ReadingView,
        tests::{page_of, settle, wheel},
    },
    test_support::px,
};

/// Whether the list shows the row of the file being read, clear of the folder over the top.
fn is_listed_in_view(view: &Entity<ReadingView>, cx: &mut VisualTestContext) -> bool {
    let name = view.read_with(cx, |view, _| {
        view.files[view.current_file().unwrap()].file.change.name()
    });
    let height = cx.update(|window, cx| cx.density().row_height.to_pixels(window.rem_size()));
    let list = cx.debug_bounds("reading-files").unwrap();
    let row = cx.debug_bounds(format!("row-selected:{name}").leak());
    row.is_some_and(|row| row.top() >= list.top() + height && row.bottom() <= list.bottom())
}

#[gpui::test]
fn the_list_shows_the_file_gone_to_when_that_opens_its_folder(cx: &mut TestAppContext) {
    for reduced in [false, true] {
        let (view, cx) = page_of(|cx| (reading::sweeping(cx), Vec::new()), 1400., cx);
        cx.update(|_, cx| {
            FileLayout::Tree.show_in(Scope::Everywhere, cx);
            cx.set_reduce_motion(reduced);
        });
        for file in [214, 500, 30] {
            view.update_in(cx, |view, window, cx| view.go_to_file(file, window, cx));
            settle(cx);
            assert!(is_listed_in_view(&view, cx), "file {file}");
        }
    }
}

#[gpui::test]
fn the_list_still_shows_the_file_being_read_in_the_other_layout(cx: &mut TestAppContext) {
    let (view, cx) = page_of(|cx| (reading::sweeping(cx), Vec::new()), 1400., cx);
    view.update_in(cx, |view, window, cx| view.go_to_file(500, window, cx));
    settle(cx);
    for layout in [FileLayout::Tree, FileLayout::Flat] {
        cx.update(|_, cx| layout.show_in(Scope::Everywhere, cx));
        view.update(cx, |_, cx| cx.notify());
        settle(cx);
        assert!(is_listed_in_view(&view, cx), "{layout:?}");
    }
}

#[gpui::test]
fn the_wheel_scrolls_the_list_with_the_pointer_on_the_folder_at_its_top(cx: &mut TestAppContext) {
    let (view, cx) = page_of(|cx| (reading::sweeping(cx), Vec::new()), 1400., cx);
    cx.update(|_, cx| FileLayout::Tree.show_in(Scope::Everywhere, cx));
    view.update_in(cx, |view, window, cx| view.go_to_file(214, window, cx));
    settle(cx);
    let folder = cx.debug_bounds("reading-files").unwrap().origin + point(px(40.), px(8.));
    let scrolled = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.list.scrolled());
    let before = scrolled(cx);
    wheel(cx, folder);
    assert_eq!(scrolled(cx), before + px(10.));
}
