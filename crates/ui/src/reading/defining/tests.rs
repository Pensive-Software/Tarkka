use std::{cell::RefCell, rc::Rc};

use gpui::{MouseButton, TestAppContext};
use model::{Source, fixtures::reading::UNCHANGED};

use super::*;
use crate::reading::{
    hovering::tests::{page, place},
    lines::RowKind,
    tests::settle,
};

#[gpui::test]
fn a_ctrl_click_goes_to_where_a_name_is_defined(cx: &mut TestAppContext) {
    let (view, document, cx) = page(cx);
    let linked = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let word = view.link.as_ref()?.word.clone();
            Some(document.read(cx).text().byte_slice(word).to_string())
        })
    };
    let call = place(&view, &document, "waiting(&hold", cx);
    let held = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_mouse_move(call, None, Modifiers::none());
    assert_eq!(linked(cx), None);
    cx.simulate_modifiers_change(held);
    assert_eq!(linked(cx).as_deref(), Some("waiting"));
    cx.simulate_modifiers_change(Modifiers::none());
    assert_eq!(linked(cx), None);

    cx.simulate_mouse_move(call, None, held);
    cx.simulate_mouse_down(call, MouseButton::Left, held);
    cx.simulate_mouse_up(call, MouseButton::Left, held);
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let text = document.read(cx).text();
        let defined = text.to_string().find("fn waiting").unwrap();
        let pick = view.pick.unwrap();
        assert_eq!(pick.to, DiffLine::New(text.byte_to_line(defined)));
        assert_eq!((view.picked_by, pick.from), (PickedBy::Pointer, pick.to));
    });

    // Without Ctrl it picks the line that was clicked.
    cx.simulate_mouse_move(call, None, Modifiers::none());
    cx.simulate_click(call, Modifiers::none());
    view.read_with(cx, |view, cx| {
        let text = document.read(cx).text();
        let called = text.to_string().find("waiting(&hold").unwrap();
        assert_eq!(
            view.pick.unwrap().to,
            DiffLine::New(text.byte_to_line(called))
        );
    });
}

#[gpui::test]
fn a_definition_in_a_fold_opens_it_and_one_in_another_file_is_asked_for(cx: &mut TestAppContext) {
    let (view, _, cx) = page(cx);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let hears = asked.clone();
    let _asking = cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &ReadingEvent, _| {
            if let ReadingEvent::OpenDefinition(key, offset) = event {
                hears.borrow_mut().push((key.clone(), *offset));
            }
        })
    });
    // The first line that's folded away.
    let (key, offset, file, line) = view.read_with(cx, |view, cx| {
        let (file, line) = (view.lines.rows.iter())
            .find_map(|row| match &row.kind {
                RowKind::Code(crate::editor::Row::Fold { lines, .. }) => {
                    Some((row.file, lines.start))
                }
                _ => None,
            })
            .expect("the sample has folds");
        let document = view.files[file].file.document.as_ref().unwrap().read(cx);
        let offset = document.text().line_to_byte(line);
        (document.key().clone(), offset, file, DiffLine::New(line))
    });
    let goes = |key: &FileKey, cx: &mut gpui::VisualTestContext| {
        let goes = view.update_in(cx, |view, window, cx| {
            view.go_to_offset(key, offset, window, cx)
        });
        settle(cx);
        goes
    };
    assert!(goes(&key, cx));
    view.update_in(cx, |view, window, cx| {
        let row = view.lines.row_of(file, line).expect("its fold opened");
        assert_eq!(view.pick.unwrap().to, line);
        let band = view.band(window, cx).unwrap();
        assert!(view.geometry.top(row) >= band.top && view.geometry.bottom(row) <= band.bottom);
        assert_eq!(view.current_file(), Some(file));
    });

    let elsewhere = FileKey {
        path: "crates/ferry/src/unchanged.rs".into(),
        ..key.clone()
    };
    assert!(!goes(&elsewhere, cx));
    let before = FileKey {
        source: Source::Uncommitted,
        ..key
    };
    assert!(!goes(&before, cx), "it's another version of the file");
    assert!(asked.borrow().is_empty());
}

#[gpui::test]
fn a_ctrl_click_on_a_name_another_file_defines_asks_for_that_file(cx: &mut TestAppContext) {
    let (view, document, cx) = page(cx);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let hears = asked.clone();
    let _asking = cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &ReadingEvent, _| {
            if let ReadingEvent::OpenDefinition(key, offset) = event {
                hears.borrow_mut().push((key.clone(), *offset));
            }
        })
    });
    let name = place(&view, &document, "Platform) {", cx);
    let held = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_mouse_move(name, None, held);
    cx.simulate_click(name, held);
    cx.run_until_parked();
    let (path, text) = UNCHANGED;
    let source = view.read_with(cx, |view, _| view.source().unwrap());
    let key = FileKey {
        source,
        path: path.into(),
    };
    assert_eq!(*asked.borrow(), [(key, text.find("Platform {").unwrap())]);
}
