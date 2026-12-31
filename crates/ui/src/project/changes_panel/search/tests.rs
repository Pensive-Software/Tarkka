use super::*;

/// A commit that's a merge if its title starts with `Merge`.
fn commit(sha: &str, author: &str, title: &str, description: Option<&str>) -> Commit {
    Commit {
        sha: sha.to_owned().into(),
        author: author.to_owned().into(),
        title: title.to_owned().into(),
        description: description.map(|it| it.to_owned().into()),
        pushed: true,
        merge: title.starts_with("Merge"),
    }
}

fn found(typed: &str, merges: bool) -> Found {
    let history = History::new(vec![
        commit("add1e07", "Ana", "Hold a boat for a late train", None),
        commit(
            "3b1add2",
            "Leif",
            "Sort the board",
            Some("The late ones\ncome first."),
        ),
        commit("77c3e10", "Ana", "Merge holds", None),
    ]);
    Found::new(&history, words(typed), merges)
}

#[test]
fn every_word_is_in_the_title_description_author_or_starts_the_sha() {
    assert_eq!(found("LATE", true).shas, ["add1e07", "3b1add2"]);
    assert_eq!(found("late leif", true).shas, ["3b1add2"]);
    assert_eq!(found("ana hold", true).shas, ["add1e07", "77c3e10"]);
    assert_eq!(found("add", true).shas, ["add1e07"]);
    assert!(found("late sail", true).shas.is_empty());
}

#[test]
fn hidden_merges_arent_found_or_counted() {
    let found = found("hold", false);
    assert_eq!((found.shas, found.of), (vec!["add1e07".into()], 2));
}

#[test]
fn words_that_overlap_are_marked_once() {
    let found = found("hold old a", true);
    assert_eq!(found.marks("Hold a boat"), [0..4, 5..6, 9..10]);
}
