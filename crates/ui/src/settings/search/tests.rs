use components::IconName;
use settings::{Control, Setting};

use super::*;
use crate::settings::outline::Page;

static TABS: Setting<bool> = Setting {
    key: "palette.show_tabs",
    name: "Tabs",
    description: "All, Active and Commands in the search field",
    default: true,
    control: Control::Toggle,
};
static TOASTS: Setting<bool> = Setting {
    key: "notices.toasts",
    name: "Toasts",
    description: "Show a toast when long work finishes",
    default: true,
    control: Control::Toggle,
};
static THEME: Setting<bool> = Setting {
    key: "theme",
    name: "Theme",
    description: "The colors",
    default: true,
    control: Control::Toggle,
};

fn outline() -> Vec<Category> {
    let category = |name, setting: &'static dyn AnySetting| Category {
        name,
        icon: IconName::Settings,
        description: "",
        scope: settings::Scope::Everywhere,
        fixed: false,
        pages: vec![Page {
            run_configs: None,
            name: "Page",
            settings: vec![setting],
            cards: Vec::new(),
        }],
    };
    vec![
        category("Appearance", &THEME),
        category("Command palette", &TABS),
        category("Notices", &TOASTS),
    ]
}

#[test]
fn the_category_being_read_ranks_first() {
    let hits = search(&outline(), "t", 2);
    let names = |hits: &[Hit]| {
        hits.iter()
            .map(|hit| hit.setting.name())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&hits.here), ["Toasts"]);
    assert!(names(&hits.elsewhere).contains(&"Tabs"));
    assert!(!names(&hits.elsewhere).contains(&"Toasts"));
}

#[test]
fn an_all_caps_query_finds_what_the_lowercase_one_does_in_the_same_order() {
    let outline = outline();
    let found = |query: &str| {
        let hits = search(&outline, query, 2);
        let hits = hits.here.into_iter().chain(hits.elsewhere);
        hits.map(|hit| (hit.setting.name(), hit.matches))
            .collect::<Vec<_>>()
    };
    let lowercase = found("t");
    assert_eq!(lowercase.len(), 3);
    assert_eq!(found("T"), lowercase);
    // One a name matches, and one only a description does.
    for query in ["theme", "search field"] {
        assert_eq!(found(query).len(), 1, "{query}");
        assert_eq!(found(&query.to_uppercase()), found(query));
    }
}

#[test]
fn each_other_category_stays_together() {
    let mut outline = outline();
    outline[2].pages[0].settings.push(&THEME);
    let hits = search(&outline, "t", 0);
    let categories: Vec<usize> = hits.elsewhere.iter().map(|hit| hit.category).collect();
    let mut grouped = categories.clone();
    grouped.dedup();
    assert_eq!(grouped.len(), 2, "{categories:?}");
}

#[test]
fn each_page_stays_together() {
    let mut outline = outline();
    outline[2].pages = ["First", "Second"]
        .map(|name| Page {
            run_configs: None,
            name,
            settings: vec![&TOASTS, &TABS, &THEME],
            cards: Vec::new(),
        })
        .into();
    let hits = search(&outline, "t", 2);
    let mut pages: Vec<usize> = hits.here.iter().map(|hit| hit.page).collect();
    pages.dedup();
    assert_eq!(pages.len(), 2, "{pages:?}");
}

#[test]
fn a_description_matches_only_when_it_contains_the_query() {
    let hits = search(&outline(), "search field", 0);
    let found: Vec<_> = hits
        .elsewhere
        .iter()
        .map(|hit| hit.setting.name())
        .collect();
    assert_eq!(found, ["Tabs"]);
    assert!(hits.elsewhere[0].matches.is_empty());
    assert!(search(&outline(), "colrs", 0).is_empty());
}
