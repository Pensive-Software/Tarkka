use model::Source;

use super::*;

fn file(name: &str) -> Tab {
    let key = FileKey {
        source: Source::Uncommitted,
        path: name.into(),
    };
    Tab::File(FileTab::new(key, false, false))
}

fn names(tabs: &Tabs) -> Vec<String> {
    tabs.iter()
        .map(|tab| match tab {
            Tab::File(file) => file.key.path.display().to_string(),
            Tab::Item(_) => unreachable!("only files here"),
        })
        .collect()
}

fn selected(tabs: &Tabs) -> Option<String> {
    let file = tabs.selected_file()?;
    Some(file.key.path.display().to_string())
}

#[test]
fn closing_the_selected_tab_goes_back_to_the_one_selected_before() {
    let mut tabs = Tabs::default();
    for name in ["a", "b", "c"] {
        tabs.push(file(name));
    }
    tabs.select(0);
    tabs.select(2);
    tabs.close(2);
    assert_eq!(selected(&tabs).as_deref(), Some("a"));
    tabs.close(0);
    assert_eq!(selected(&tabs).as_deref(), Some("b"));
    tabs.close(0);
    assert_eq!(selected(&tabs), None);
}

#[test]
fn closing_another_tab_keeps_the_selected_one() {
    let mut tabs = Tabs::default();
    for name in ["a", "b", "c"] {
        tabs.push(file(name));
    }
    tabs.select(1);
    tabs.close(0);
    assert_eq!(names(&tabs), ["b", "c"]);
    assert_eq!(selected(&tabs).as_deref(), Some("b"));
}

#[test]
fn a_moved_tab_takes_its_place_among_the_others_and_the_selection_stays() {
    let mut tabs = Tabs::default();
    for name in ["a", "b", "c", "d"] {
        tabs.push(file(name));
    }
    tabs.select(1);
    tabs.move_to(0, 2);
    assert_eq!(names(&tabs), ["b", "c", "a", "d"]);
    assert_eq!(selected(&tabs).as_deref(), Some("b"));
    tabs.move_to(3, 0);
    assert_eq!(names(&tabs), ["d", "b", "c", "a"]);
    assert_eq!(selected(&tabs).as_deref(), Some("b"));
}

#[test]
fn an_inserted_tab_goes_at_its_place_and_is_selected() {
    let mut tabs = Tabs::default();
    for name in ["a", "b"] {
        tabs.push(file(name));
    }
    tabs.insert(1, file("c"));
    tabs.insert(9, file("d"));
    assert_eq!(names(&tabs), ["a", "c", "b", "d"]);
    assert_eq!(selected(&tabs).as_deref(), Some("d"));
    tabs.close(3);
    assert_eq!(selected(&tabs).as_deref(), Some("c"));
}

#[test]
fn appended_tabs_go_at_the_end_as_selected_before_the_others() {
    let mut tabs = Tabs::default();
    let mut other = Tabs::default();
    for name in ["a", "b"] {
        tabs.push(file(name));
    }
    for name in ["c", "d"] {
        other.push(file(name));
    }
    tabs.select(0);
    tabs.append(other);
    assert_eq!(names(&tabs), ["a", "b", "c", "d"]);
    assert_eq!(selected(&tabs).as_deref(), Some("a"));
    tabs.close(0);
    assert_eq!(selected(&tabs).as_deref(), Some("b"));
    tabs.close(0);
    assert_eq!(selected(&tabs).as_deref(), Some("d"));
}
