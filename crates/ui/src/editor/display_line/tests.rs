use gpui::{Hsla, font};

use super::*;

fn base() -> TextRun {
    TextRun {
        len: 0,
        font: font("Mono"),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

#[test]
fn anchored_text_keeps_its_style_and_maps_to_one_document_offset() {
    let source = "aé😀";
    let start = 40;
    let hint = |anchor, text: &'static str| InlineText {
        anchor,
        text: text.into(),
        style: TextRun {
            color: Hsla::red(),
            ..base()
        },
    };
    let inserts = [hint(40, ">"), hint(43, ": "), hint(43, "型"), hint(47, "!")];
    let line = DisplayLine::compose(
        start,
        source.into(),
        runs(
            source,
            base(),
            &[(1..3, Hsla::blue())],
            &[],
            Underlines::default(),
        ),
        &inserts,
    );
    assert_eq!(line.text.as_ref(), ">aé: 型😀!");
    let parts: Vec<_> = line
        .parts
        .iter()
        .map(|part| {
            let bytes = part.display_start..part.display_start + part.style.len;
            (&line.text[bytes], part.source(), part.style.color)
        })
        .collect();
    assert_eq!(
        parts,
        [
            (">", 40..40, Hsla::red()),
            ("a", 40..41, base().color),
            ("é", 41..43, Hsla::blue()),
            (": ", 43..43, Hsla::red()),
            ("型", 43..43, Hsla::red()),
            ("😀", 43..47, base().color),
            ("!", 47..47, Hsla::red())
        ]
    );
    for (document, display) in [(40, 0), (41, 2), (43, 4), (47, 13)] {
        assert_eq!(line.display_offset(document), display);
        assert_eq!(line.source_offset(display), document);
    }
    for display in [4, 5, 6, 9] {
        assert_eq!(line.source_offset(display), 43);
    }
    assert_eq!(line.source_offset(line.text.len()), 47);
}

#[test]
fn an_insert_can_occupy_an_empty_line() {
    let insert = InlineText {
        anchor: 12,
        text: "hint".into(),
        style: base(),
    };
    let line = DisplayLine::compose(12, String::new(), vec![], &[insert]);
    assert_eq!(line.text.as_ref(), "hint");
    assert_eq!(line.display_offset(12), 0);
    for display in 0..=4 {
        assert_eq!(line.source_offset(display), 12);
    }
}

#[test]
fn highlights_split_the_line_into_runs() {
    let red = Hsla::red();
    let underlines = Underlines {
        marked: Some(&(4..6)),
        ..Underlines::default()
    };
    let runs = runs("0123456789", base(), &[], &[(2..5, red)], underlines);
    let lens: Vec<_> = runs.iter().map(|run| run.len).collect();
    assert_eq!(lens, [2, 2, 1, 1, 4]);
    assert_eq!(runs[1].background_color, Some(red));
    assert!(runs[2].underline.is_some() && runs[2].background_color.is_some());
    assert!(runs[3].underline.is_some() && runs[3].background_color.is_none());
}

#[test]
fn the_ime_underline_replaces_a_links_which_replaces_a_problems() {
    let red = Hsla::red();
    let blue = Hsla::blue();
    let problem = UnderlineStyle {
        color: Some(red),
        thickness: HAIRLINE,
        wavy: true,
    };
    let underlines = Underlines {
        problems: &[(1..6, problem)],
        marked: Some(&(7..9)),
        link: Some(&(4..8)),
    };
    let runs = runs("0123456789", base(), &[(0..10, blue)], &[], underlines);
    // Each byte's underline: none, wavy for the problem, the link's in the text's color,
    // or the IME's in the base color.
    let marks: String = runs
        .iter()
        .flat_map(|run| {
            let mark = match run.underline {
                None => '.',
                Some(underline) if underline.wavy => '~',
                Some(underline) if underline.color == Some(blue) => '-',
                Some(_) => '_',
            };
            std::iter::repeat_n(mark, run.len)
        })
        .collect();
    assert_eq!(marks, ".~~~---__.");
}

#[test]
fn source_text_is_found_under_the_pointer_and_anchored_text_is_not() {
    let hint = InlineText {
        anchor: 12,
        text: ": int".into(),
        style: base(),
    };
    let line = DisplayLine::compose(
        10,
        "a=b".into(),
        vec![TextRun { len: 3, ..base() }],
        &[hint],
    );
    assert_eq!(line.text.as_ref(), "a=: intb");
    assert_eq!(line.source_at(0), Some(10));
    assert_eq!(line.source_at(1), Some(11));
    assert_eq!(line.source_at(3), None);
    assert_eq!(line.source_at(7), Some(12));
    assert_eq!(line.source_at(8), None);
}

#[test]
fn ranges_from_other_lines_clip_to_this_line_on_character_boundaries() {
    let source = "x\r\né😀z\r\na";
    let start = source.find('é').unwrap();
    let text = &source[start..source.find('z').unwrap() + 1];
    let syntax = local_range(text, start, &(0..start + 6)).unwrap();
    let marked = local_range(text, start, &(start + 2..source.len())).unwrap();
    let blue = Hsla::blue();
    let background = Hsla::red();
    let underlines = Underlines {
        marked: Some(&marked),
        ..Underlines::default()
    };
    let runs = runs(
        text,
        base(),
        &[(syntax, blue)],
        &[(2..6, background)],
        underlines,
    );
    assert_eq!(
        runs.iter().map(|run| run.len).collect::<Vec<_>>(),
        [2, 4, 1]
    );
    assert_eq!(runs[1].color, blue);
    assert_eq!(runs[1].background_color, Some(background));
    assert!(runs[1].underline.is_some());
    assert_eq!(runs[2].color, base().color);
    assert!(runs[2].underline.is_some());
    assert_eq!(runs[2].background_color, None);
    assert_eq!(local_range(text, start, &(start + 1..start + 2)), None);
}
