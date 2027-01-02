use gpui::{FontStyle, TestAppContext};

use super::*;
use crate::editor::display_line::InlineText;

/// Without a `width`, everything is on one row.
fn layout(display: Rc<DisplayLine>, width: Option<Pixels>, window: &Window) -> LineLayout {
    let wrap = width.map(|width| (WrapIndent::Hanging, width));
    LineLayout {
        line: 0,
        bounds: Bounds::default(),
        visible: Bounds::default(),
        cursor: None,
        wrapped: wrapped_line(display, wrap, &window.text_style(), window),
        line_height: window.line_height(),
    }
}

#[gpui::test]
fn clicking_an_inline_hint_or_the_source_after_it(cx: &mut TestAppContext) {
    cx.add_empty_window().update(|window, _| {
        let base = window.text_style().to_run(3);
        let mut hint_style = base.clone();
        hint_style.font.style = FontStyle::Italic;
        let hint = InlineText {
            anchor: 11,
            text: ": int".into(),
            style: hint_style,
        };
        let display = Rc::new(DisplayLine::compose(10, "a=b".into(), vec![base], &[hint]));
        let shaped = shape(&display, &window.text_style(), window);
        let inside_hint = point(shaped.x_for_index(3), Pixels::ZERO);
        let after_equals = point(shaped.x_for_index(7), Pixels::ZERO);
        let layout = layout(display, None, window);
        assert!(layout.position_of(11, Pixels::ZERO).x < inside_hint.x);
        assert_eq!(layout.offset_at(inside_hint, Pixels::ZERO), 11);
        assert_eq!(layout.offset_at(after_equals, Pixels::ZERO), 12);
        assert_eq!(layout.position_of(12, Pixels::ZERO), after_equals);
    });
}

#[gpui::test]
fn a_wrapped_line_maps_each_row_to_its_own_bytes(cx: &mut TestAppContext) {
    cx.add_empty_window().update(|window, _| {
        let text = "    first second third";
        let base = window.text_style().to_run(text.len());
        let display = Rc::new(DisplayLine::compose(0, text.into(), vec![base], &[]));
        let shaped = shape(&display, &window.text_style(), window);
        // Wide enough for "first " and not for "second" after it.
        let width = shaped.x_for_index(text.find("second").unwrap() + 3);
        let layout = layout(display, Some(width), window);
        let line_height = layout.line_height();
        let second = text.find("second").unwrap();
        assert_eq!(layout.row_of(second - 1), 0);
        assert_eq!(layout.row_of(second), 1);
        let row_two = layout.position_of(second, Pixels::ZERO);
        assert_eq!(row_two.y, line_height);
        // Continuations hang past the line's own indentation.
        assert!(row_two.x > shaped.x_for_index(4));
        // A click past the end of the first row stays on it, short of the break.
        let past_first = point(width * 2., line_height / 2.);
        assert_eq!(layout.offset_at(past_first, Pixels::ZERO), second - 1);
        let on_second = point(row_two.x, line_height * 1.5);
        assert_eq!(layout.offset_at(on_second, Pixels::ZERO), second);
        assert_eq!(layout.source_under(on_second, Pixels::ZERO), Some(second));
    });
}

#[gpui::test]
fn a_selected_line_break_shows_past_a_hint_at_the_lines_end(cx: &mut TestAppContext) {
    cx.add_empty_window().update(|window, _| {
        let style = window.text_style();
        let hint = InlineText {
            anchor: 3,
            text: ": int".into(),
            style: style.to_run(5),
        };
        let display = DisplayLine::compose(0, "a=b".into(), vec![style.to_run(3)], &[hint]);
        let display = Rc::new(display);
        let wrapped = wrapped_line(display.clone(), None, &style, window);
        let selected_rows = Rc::<RefCell<SelectedRows>>::default();
        let element = LineElement {
            display,
            as_tall_as: None,
            fills: Vec::new(),
            scroll_x: Pixels::ZERO,
            wrap: None,
            interaction: Some(LineInteraction {
                line: 0,
                selection: Some(LineSelection {
                    bytes: 0..3,
                    past_end: true,
                    goes_on: GoesOn::default(),
                }),
                cursor: None,
                autoscroll: None,
                layouts: Layouts::default(),
                selected_rows: selected_rows.clone(),
            }),
        };
        let placed = element.place_selection(&wrapped, Bounds::default(), window);
        assert_eq!(placed, 0..1);
        let right = selected_rows.borrow().bounds()[0].right();
        assert!(right > wrapped.shaped.width, "{right:?}");
    });
}
