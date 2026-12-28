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

/// Unset, it's flat, except on a pull request.
static FILE_LAYOUT: Setting<Option<FileLayout>> = Setting {
    key: "changed_files",
    name: "Changed files",
    description: "Flat lists them one under the other. Tree puts them in their folders, as pull \
                  requests do until you pick one",
    default: None,
    control: Control::Segmented(&|_, _| {
        let choice = |layout: FileLayout| Choice::new(Some(layout), layout.label());
        vec![
            choice(FileLayout::Flat).also(None),
            choice(FileLayout::Tree),
        ]
    }),
};

impl FileLayout {
    pub fn shown_in(scope: Scope, cx: &App) -> Self {
        Self::picked_in(scope, cx).unwrap_or(Self::Flat)
    }

    /// `None` until one is picked, for a list that isn't flat until then.
    pub fn picked_in(scope: Scope, cx: &App) -> Option<Self> {
        FILE_LAYOUT.get_in(scope, cx)
    }

    /// Changes the layout `scope` shows, in its own settings if they set one.
    pub fn show_in(self, scope: Scope, cx: &mut App) {
        let owner = cx
            .default_global::<Settings>()
            .owner(scope, FILE_LAYOUT.key);
        FILE_LAYOUT.set_in(Some(self), owner, cx);
    }

    /// The switch between the two, for the row over a list in this one.
    pub fn switch(self, scope: Scope) -> SegmentedControl {
        let at = Self::VARIANTS.iter().position(|layout| *layout == self);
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
