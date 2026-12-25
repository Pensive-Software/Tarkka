//! The setting for how changed files are listed, flat or as a tree, which the switch over them
//! changes too.

use components::{IconName, SegmentedControl};
use gpui::App;
use serde::{Deserialize, Serialize};
use settings::{AnySetting, Choice, Control, Page, Scope, Setting, Settings};
use strum::VariantArray;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, VariantArray)]
#[serde(rename_all = "lowercase")]
pub(crate) enum FileLayout {
    Flat,
    Tree,
}

static FILE_LAYOUT: Setting<FileLayout> = Setting {
    key: "changed_files",
    name: "Changed files",
    description: "Flat lists them one under the other. Tree puts them in their folders",
    default: FileLayout::Flat,
    control: Control::Segmented(|_, _| {
        FileLayout::VARIANTS
            .iter()
            .map(|layout| Choice::new(*layout, layout.label()))
            .collect()
    }),
};

impl FileLayout {
    pub fn shown_in(scope: Scope, cx: &App) -> Self {
        FILE_LAYOUT.get_in(scope, cx)
    }

    /// Changes the layout `scope` shows, in its own settings if they set one.
    pub fn show_in(self, scope: Scope, cx: &mut App) {
        let owner = cx
            .default_global::<Settings>()
            .owner(scope, FILE_LAYOUT.key);
        Settings::edit_in(owner, cx, |cx| FILE_LAYOUT.set(self, cx));
    }

    /// The switch between the two, for the row over the list it changes.
    pub fn switch(scope: Scope, cx: &App) -> SegmentedControl {
        let shown = Self::shown_in(scope, cx);
        let at = Self::VARIANTS.iter().position(|layout| *layout == shown);
        SegmentedControl::icons("file-layout", Self::VARIANTS.iter().map(|it| it.icon()), at)
            .tooltips(Self::VARIANTS.iter().map(|it| it.label()))
            .on_select(move |index, _, cx| Self::VARIANTS[index].show_in(scope, cx))
    }

    fn icon(self) -> IconName {
        match self {
            FileLayout::Flat => IconName::List,
            FileLayout::Tree => IconName::ListTree,
        }
    }

    fn label(self) -> &'static str {
        match self {
            FileLayout::Flat => "Flat",
            FileLayout::Tree => "Tree",
        }
    }
}

pub(crate) fn declare_settings(cx: &mut App) {
    let page = Page::new(&crate::GIT, "Changes");
    Settings::declare(page, [&FILE_LAYOUT as &dyn AnySetting], cx);
}
