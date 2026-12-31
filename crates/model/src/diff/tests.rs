use super::*;

fn changes(old: &str, new: &str) -> Vec<(Range<usize>, Range<usize>)> {
    LineDiff::new(old, new)
        .changes
        .into_iter()
        .map(|change| (change.old, change.new))
        .collect()
}

fn numbered(count: usize) -> String {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

#[test]
fn a_large_file_with_many_changes_finds_each_one() {
    let old = numbered(300_000);
    let new: String = (1..=300_000)
        .map(|line| match line % 5 {
            0 => format!("edited {line}\n"),
            _ => format!("line {line}\n"),
        })
        .collect();
    let changes = changes(&old, &new);
    assert_eq!(changes.len(), 60_000);
    assert_eq!(changes[0], (4..5, 4..5));
}

#[test]
fn a_new_file_is_all_added_and_identical_text_has_no_changes() {
    assert_eq!(changes("", "a\nb\n"), [(0..0, 0..2)]);
    assert!(changes("same\n", "same\n").is_empty());
}

#[test]
fn a_new_line_traces_back_to_where_it_was() {
    let diff = LineDiff::new("a\nb\nc\nd\n", "new\na\nc\nD\nD\n");
    let traced: Vec<_> = (0..5).map(|line| diff.trace(line)).collect();
    assert_eq!(traced, [None, Some(0), Some(2), None, None]);
}

#[test]
fn paired_lines_mark_only_the_words_that_changed() {
    let (old, new) = ("    .h(px(28.))", "    .h(density.row_height)");
    let (old_words, new_words) = changed_words(old, new);
    assert_eq!(&old[old_words[0].clone()], "px(28.)");
    assert_eq!(&new[new_words[0].clone()], "density.row_height");
}

#[test]
fn a_line_with_nothing_in_common_marks_no_words() {
    assert_eq!(changed_words("alpha", "beta"), (Vec::new(), Vec::new()));
}

#[test]
fn lines_too_long_to_compare_mark_no_words() {
    let old = "word ".repeat(MAX_WORD_DIFF_BYTES / 5);
    let new = format!("{old}more");
    assert_eq!(changed_words(&old, &new), (Vec::new(), Vec::new()));
}

#[test]
fn line_ranges_leave_out_line_endings() {
    let text = "a\r\nbc\n";
    let lines: Vec<_> = line_ranges(text)
        .into_iter()
        .map(|range| &text[range])
        .collect();
    assert_eq!(lines, ["a", "bc"]);
}

#[test]
fn a_nul_byte_makes_a_version_binary() {
    assert_eq!(
        Version::from_bytes(b"a\0b".to_vec()),
        Version::Binary(b"a\0b".as_slice().into())
    );
    assert_eq!(
        Version::from_bytes(vec![0xff]),
        Version::Binary([0xff].as_slice().into())
    );
    assert_eq!(
        Version::from_bytes(b"text".to_vec()),
        Version::Text("text".into())
    );
}

#[test]
fn a_line_is_followed_past_changes_and_to_what_replaced_it() {
    let diff = LineDiff::new("a\nb\nc\nd\ne\n", "new\na\nB\nc\ne\n");
    let followed: Vec<_> = (0..5).map(|line| diff.follow(line)).collect();
    // The second was replaced, and the fourth is gone, so the next one is where it was.
    assert_eq!(followed, [Ok(1), Err(2), Ok(3), Err(4), Ok(4)]);
}
