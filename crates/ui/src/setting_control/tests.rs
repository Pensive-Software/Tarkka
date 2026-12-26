use std::path::PathBuf;

use crate::test_support::px;
use gpui::{Context, Modifiers, Render, TestAppContext, Window, div, point, prelude::*};
use settings::{Control, Setting};

use super::*;

static CACHE: Setting<Option<PathBuf>> = Setting {
    key: "cache",
    name: "Cache",
    description: "",
    default: None,
    control: Control::Folder {
        pick: Some,
        unset: |_, _| "The user's cache".into(),
    },
};

struct Row;

impl Render for Row {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let menus = SettingMenus {
            open: None,
            open_on: Rc::new(|_, _, _| {}),
            close: Rc::new(|_, _, _| {}),
        };
        div().size_full().child(setting_control(
            &CACHE,
            &CACHE.state(Scope::Everywhere, cx),
            Scope::Everywhere.into(),
            &menus,
        ))
    }
}

#[gpui::test]
fn clicking_a_folder_asks_for_one_and_sets_the_one_picked(cx: &mut TestAppContext) {
    crate::test_support::init(cx);
    let (_, ref mut cx) = cx.add_window_view(|_, _| Row);
    cx.simulate_click(point(px(20.), px(10.)), Modifiers::none());
    assert!(cx.platform().did_prompt_for_paths());
    let folder = PathBuf::from("/caches/tarkka");
    cx.platform().simulate_path_prompt_response({
        let folder = folder.clone();
        move |_| Some(vec![folder])
    });
    cx.run_until_parked_with_frame();
    assert_eq!(cx.update(|window, cx| CACHE.get(window, cx)), Some(folder));
}
