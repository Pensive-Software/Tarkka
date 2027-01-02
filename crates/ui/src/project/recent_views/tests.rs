use super::*;

fn file(name: &str, source: Source) -> RecentView {
    let path = name.into();
    RecentView::File(FileKey { source, path })
}

fn uncommitted(name: &str) -> RecentView {
    file(name, Source::Uncommitted)
}

#[test]
fn what_was_shown_last_comes_first_and_is_listed_once() {
    let mut recent = RecentViews::default();
    for name in ["a", "b", "c", "a"] {
        recent.visit(uncommitted(name));
    }
    assert_eq!(recent.views, ["a", "c", "b"].map(uncommitted));
}

#[test]
fn only_the_most_recent_are_remembered() {
    let mut recent = RecentViews::default();
    for index in 0..=MOST {
        recent.visit(uncommitted(&index.to_string()));
    }
    assert_eq!(recent.views.len(), MOST);
    assert!(!recent.views.contains(&uncommitted("0")));
}

#[test]
fn an_undone_commit_takes_its_page_and_files_with_it() {
    let commit = Source::Commit("abc".into());
    let mut recent = RecentViews::default();
    recent.visit(uncommitted("a"));
    recent.visit(RecentView::Page(commit.clone()));
    recent.visit(file("a", commit.clone()));
    recent.forget_source(&commit);
    assert_eq!(recent.views, [uncommitted("a")]);
}
