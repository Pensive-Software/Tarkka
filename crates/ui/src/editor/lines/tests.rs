use super::*;

/// `text` after `edits`.
fn edited(text: &str, edits: &[Edit]) -> String {
    let mut text = text.to_owned();
    for (range, replacement) in edits.iter().rev() {
        text.replace_range(range.clone(), replacement);
    }
    text
}

#[test]
fn a_selection_that_ends_at_a_lines_start_leaves_that_line_out() {
    let text = Rope::from_str("one\ntwo\nthree");
    assert_eq!(touched(&text, &(1..5)), 0..=1);
    assert_eq!(touched(&text, &(1..4)), 0..=0);
    // The cursor's own line counts, even with the cursor at its start.
    assert_eq!(touched(&text, &(4..4)), 1..=1);
}

#[test]
fn outdenting_takes_one_level_off_each_line() {
    let source = "        deep\n  short\n\t\ttabs\nnone\n     five";
    let text = Rope::from_str(source);
    let edits = outdents(&text, 0..=4);
    assert_eq!(
        edited(source, &edits),
        "    deep\nshort\n\ttabs\nnone\n five"
    );
}

#[test]
fn indenting_skips_blank_lines_and_follows_the_lines_tabs() {
    let source = "one\n\n    two";
    let edits = indents(&Rope::from_str(source), 0..=2);
    assert_eq!(edited(source, &edits), "    one\n\n        two");

    let source = "one\n\ttwo";
    let edits = indents(&Rope::from_str(source), 0..=1);
    assert_eq!(edited(source, &edits), "\tone\n\t\ttwo");
}

/// `source` with every line's comment toggled.
fn toggled(source: &str, comment: Comment) -> String {
    let text = Rope::from_str(source);
    let lines = 0..=text.len_lines() - 1;
    edited(source, &comment_toggles(&text, lines, comment))
}

#[test]
fn line_comments_line_up_at_the_shallowest_indentation_and_come_off_again() {
    let slashes = Comment::Line("//");
    let source = "    if ready {\n\n        go();\n    }";
    let commented = "    // if ready {\n\n    //     go();\n    // }";
    assert_eq!(toggled(source, slashes), commented);
    assert_eq!(toggled(commented, slashes), source);
    // A marker with no space after it comes off too.
    assert_eq!(toggled("//a\n  // b", slashes), "a\n  b");
}

#[test]
fn a_marker_never_lands_inside_a_wide_space() {
    let slashes = Comment::Line("//");
    // The second line starts with a no-break space, which is two bytes.
    let source = " one();\n\u{a0}two();\n\u{3000}\u{3000}three();";
    let commented = "//  one();\n// \u{a0}two();\n// \u{3000}\u{3000}three();";
    assert_eq!(toggled(source, slashes), commented);
    assert_eq!(toggled(commented, slashes), source);

    let html = Comment::Block("<!--", "-->");
    let source = "\u{a0}<p>\n  </p>\u{a0}";
    let commented = "<!-- \u{a0}<p>\n  </p> -->\u{a0}";
    assert_eq!(toggled(source, html), commented);
    assert_eq!(toggled(commented, html), source);
}

#[test]
fn lines_that_arent_all_comments_get_commented_again() {
    let source = "// done\ntodo();";
    assert_eq!(
        toggled(source, Comment::Line("//")),
        "// // done\n// todo();"
    );
}

#[test]
fn a_blank_line_alone_gets_a_comment_to_type_in() {
    assert_eq!(toggled("    ", Comment::Line("#")), "    # ");
}

#[test]
fn a_block_comment_wraps_the_lines_text_and_comes_off_again() {
    let html = Comment::Block("<!--", "-->");
    let source = "  <p>\n    hi\n  </p>  ";
    let commented = "  <!-- <p>\n    hi\n  </p> -->  ";
    assert_eq!(toggled(source, html), commented);
    assert_eq!(toggled(commented, html), source);

    let css = Comment::Block("/*", "*/");
    assert_eq!(toggled("/* */", css), "");
    assert_eq!(toggled("/**/", css), "");
    // Too short to be both markers, so it's wrapped.
    assert_eq!(toggled("/*/", css), "/* /*/ */");
}

#[test]
fn offsets_stay_on_the_text_they_were_on() {
    // Two lines of "    ab", each losing its indentation.
    let edits = [(0..4, ""), (7..11, "")];
    assert_eq!(follow(5, &edits, true), 1);
    assert_eq!(follow(12, &edits, true), 4);
    // Inside removed text, an offset goes to where that text was.
    assert_eq!(follow(2, &edits, true), 0);
    assert_eq!(follow(9, &edits, true), 3);

    let edits = [(3..3, "    ")];
    assert_eq!(follow(3, &edits, true), 7);
    assert_eq!(follow(3, &edits, false), 3);
    assert_eq!(follow(2, &edits, true), 2);
}
