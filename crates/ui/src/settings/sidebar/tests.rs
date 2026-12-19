use components::IconName;
use settings::{AnySetting, Control, Setting};

use super::*;
use crate::settings::outline::Page;

static ONE: Setting<bool> = Setting {
    key: "one",
    name: "One",
    description: "",
    default: true,
    control: Control::Toggle,
};
static TWO: Setting<bool> = Setting {
    key: "two",
    name: "Two",
    description: "",
    default: true,
    control: Control::Toggle,
};

fn category() -> Category {
    let page = |name, settings: Vec<&'static dyn AnySetting>| Page {
        run_configs: None,
        name,
        settings,
        cards: Vec::new(),
    };
    Category {
        name: "Category",
        icon: IconName::Settings,
        description: "",
        scope: settings::Scope::Everywhere,
        fixed: false,
        pages: vec![page("Single", vec![&ONE]), page("Double", vec![&ONE, &TWO])],
    }
}

#[test]
fn only_the_open_page_lists_its_settings() {
    let double = ListRow::Setting {
        page: 1,
        setting: 1,
    };
    let rows = list_rows(&category(), Some(1));
    assert_eq!(rows.len(), 4);
    assert_eq!(row_of(&rows, 1, 1), rows.iter().position(|r| *r == double));
    assert_eq!(list_rows(&category(), Some(0)).len(), 2);
    assert_eq!(list_rows(&category(), None).len(), 2);
}

#[test]
fn a_setting_without_a_row_shows_on_its_page() {
    let rows = list_rows(&category(), Some(0));
    assert_eq!(row_of(&rows, 1, 1), Some(1));
    assert_eq!(row_of(&rows, 0, 0), Some(0));
}
