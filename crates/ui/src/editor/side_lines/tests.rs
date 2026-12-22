use super::*;
use crate::editor::conflicts::tests::found;

/// What each side shows in the only conflict of `merged`: a line after ` `, `+` or `-`, as a
/// diff writes it, and the line it pairs with after `~`. The sides' files are what taking each
/// side leaves.
fn shown(base: Option<&str>, merged: &str) -> [Vec<String>; 2] {
    let files = SIDES.map(|side| taking(&Rope::from_str(merged), side));
    shown_from(base, files.each_ref().map(String::as_str), merged)
}

/// [`shown`], with the sides' files given.
fn shown_from(base: Option<&str>, files: [&str; 2], merged: &str) -> [Vec<String>; 2] {
    let text = Rope::from_str(merged);
    let started = base.map(|base| Base::new(Rope::from_str(base), files));
    let conflicts = found(merged).0;
    let ours: Vec<_> = merged.lines().collect();
    let base_lines: Vec<_> = base.unwrap_or_default().lines().collect();
    let paired = |lines: &[&str], pair: Option<usize>| {
        pair.map_or(String::new(), |pair| format!("~{}", lines[pair]))
    };
    let mut found = Sided::new(
        &text,
        &text,
        conflicts.framed(),
        Some(files),
        started.as_ref(),
    )
    .conflicts;
    assert_eq!(found.len(), 1);
    found.remove(0).sides.map(|lines| {
        let line = |line: &SideLine| match *line {
            SideLine::Own {
                line, added, pair, ..
            } => {
                let mark = if added { '+' } else { ' ' };
                format!("{mark}{}{}", ours[line], paired(&base_lines, pair))
            }
            SideLine::Removed { line, pair } => {
                format!("-{}{}", base_lines[line], paired(&ours, pair))
            }
        };
        lines.iter().map(line).collect()
    })
}

#[test]
fn each_side_is_marked_against_what_both_started_from() {
    let merged = "top\n<<<<<<< HEAD\nA\nb\n=======\na\nc\nd\n>>>>>>> side\nend\n";
    let [ours, theirs] = shown(Some("top\na\nb\nend\n"), merged);
    assert_eq!(ours, ["-a~A", "+A~a", " b"]);
    assert_eq!(theirs, [" a", "-b~c", "+c~b", "+d"]);
}

#[test]
fn a_side_that_only_removed_lines_shows_them() {
    let merged = "top\n<<<<<<< HEAD\n=======\nA\n>>>>>>> side\nend\n";
    let [ours, theirs] = shown(Some("top\na\nend\n"), merged);
    assert_eq!(ours, ["-a"]);
    assert_eq!(theirs, ["-a~A", "+A~a"]);
}

#[test]
fn lines_merged_in_above_a_conflict_dont_shift_its_marks() {
    let merged = "new\ntop\n<<<<<<< HEAD\nA\n=======\nB\n>>>>>>> side\nend\n";
    let files = ["top\nA\nend\n", "new\ntop\nB\nend\n"];
    let [ours, theirs] = shown_from(Some("top\na\nend\n"), files, merged);
    assert_eq!(ours, ["-a~A", "+A~a"]);
    assert_eq!(theirs, ["-a~B", "+B~a"]);
}

#[test]
fn a_change_that_runs_into_a_conflict_keeps_its_own_removed_lines() {
    // Both sides turned `a` into `x`, which Git leaves out of the conflict on the line below.
    let merged = "top\nx\n<<<<<<< HEAD\nA\n=======\nB\n>>>>>>> side\nend\n";
    let [ours, theirs] = shown(Some("top\na\nb\nend\n"), merged);
    assert_eq!(ours, ["-b~A", "+A~b"]);
    assert_eq!(theirs, ["-b~B", "+B~b"]);
}

#[test]
fn nothing_is_marked_without_a_base() {
    let merged = "<<<<<<< HEAD\nA\n=======\nB\n>>>>>>> side\n";
    let [ours, theirs] = shown(None, merged);
    assert_eq!((ours, theirs), (vec![" A".into()], vec![" B".into()]));
}

#[test]
fn a_side_edited_in_the_merged_text_is_marked_as_it_reads_now() {
    let merged = "top\n<<<<<<< HEAD\nb\nmore\n=======\nB\n>>>>>>> side\nend\n";
    let files = ["top\nA\nend\n", "top\nB\nend\n"];
    let [ours, theirs] = shown_from(Some("top\na\nend\n"), files, merged);
    assert_eq!(ours, ["-a~b", "+b~a", "+more"]);
    assert_eq!(theirs, ["-a~B", "+B~a"]);
}

#[test]
fn a_last_line_without_a_line_break_is_the_same_line_inside_a_conflict() {
    // Git ends every line in a conflict with a line break, whether or not the file's has one.
    let files = ["top\nA\nb", "top\nB\nc"];
    for ending in ["\n", "\r\n"] {
        let merged = "top\n<<<<<<< HEAD\nA\nb\n=======\nB\nc\n>>>>>>> side\n";
        let [merged, base] = [merged, "top\na\nb"].map(|text| text.replace('\n', ending));
        let files = files.map(|text| text.replace('\n', ending));
        let files = files.each_ref().map(String::as_str);
        let [ours, theirs] = shown_from(Some(&base), files, &merged);
        assert_eq!(ours, ["-a~A", "+A~a", " b"]);
        assert_eq!(theirs, ["-a~B", "-b~c", "+B~a", "+c~b"]);
    }
}
