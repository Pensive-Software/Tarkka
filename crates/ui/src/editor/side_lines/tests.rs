use super::*;

/// What each side shows in the only conflict of `merged`: a line after ` `, `+` or `-`, as a
/// diff writes it, and the line it pairs with after `~`.
fn shown(base: Option<&str>, merged: &str) -> [Vec<String>; 2] {
    let text = Rope::from_str(merged);
    let conflicts = model::conflicts(&text);
    let ours: Vec<_> = merged.lines().collect();
    let base_lines: Vec<_> = base.unwrap_or_default().lines().collect();
    let paired = |lines: &[&str], pair: Option<usize>| {
        pair.map_or(String::new(), |pair| format!("~{}", lines[pair]))
    };
    let mut found = side_lines(base, &text, &conflicts);
    assert_eq!(found.len(), 1);
    found.remove(0).sides.map(|lines| {
        let line = |line: &SideLine| match *line {
            SideLine::Own { line, added, pair } => {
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
    let [ours, theirs] = shown(Some("top\na\nend\n"), merged);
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
