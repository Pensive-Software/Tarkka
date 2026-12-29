//! How a person's filters are kept in their settings file for the project.

use components::IconName;
use gpui::{App, SharedString};
use model::ProjectId;
use serde::{Deserialize, Serialize};
use settings::Settings;

use super::{
    filter::{By, Filter, Reviewed, Size, State, Value},
    look::{COLOR_NAMES, GRAY, ICONS},
};

const TABLE: &str = "pull_requests";

pub(crate) fn declare_settings(cx: &mut App) {
    Settings::declare_project_table::<SavedFilters>(TABLE, cx);
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SavedFilters {
    /// In the panel's order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<SavedFilter>,
}

impl SavedFilters {
    pub fn of(project: ProjectId, cx: &App) -> Self {
        cx.try_global::<Settings>()
            .and_then(|settings| settings.project_table(project, TABLE))
            .unwrap_or_default()
    }

    /// Returns false, saving nothing, while the project's file isn't valid TOML.
    pub fn save(&self, project: ProjectId, cx: &mut App) -> bool {
        Settings::set_project_table(project, TABLE, self, cx)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SavedFilter {
    pub name: SharedString,
    /// Set once one is picked.
    icon: Option<String>,
    color: String,
    text: Option<SharedString>,
    state: Option<State>,
    review: Option<Reviewed>,
    author: Option<SharedString>,
    label: Option<SharedString>,
    folder: Option<SharedString>,
    base: Option<SharedString>,
    min_lines: Option<usize>,
    max_lines: Option<usize>,
}

impl SavedFilter {
    pub fn new(name: SharedString, icon: Option<IconName>, color: usize, filter: &Filter) -> Self {
        let name_by = |by| match filter.value(by)? {
            Value::Author(name) | Value::Label(name) | Value::Folder(name) | Value::Base(name) => {
                Some(name.clone())
            }
            _ => None,
        };
        let (min_lines, max_lines) = filter.size().map_or((None, None), Size::lines);
        Self {
            name,
            icon: icon.map(|icon| <&str>::from(icon).to_string()),
            color: COLOR_NAMES[color].to_string(),
            text: Some(filter.text.clone()).filter(|text| !text.is_empty()),
            state: match filter.value(By::State) {
                Some(Value::State(state)) => Some(*state),
                _ => None,
            },
            review: match filter.value(By::Review) {
                Some(Value::Review(review)) => Some(*review),
                _ => None,
            },
            author: name_by(By::Author),
            label: name_by(By::Label),
            folder: name_by(By::Folder),
            base: name_by(By::Base),
            min_lines,
            max_lines,
        }
    }

    pub fn icon(&self) -> Option<IconName> {
        let name = self.icon.as_deref()?;
        (ICONS.iter().copied()).find(|&icon| <&str>::from(icon) == name)
    }

    pub fn color(&self) -> usize {
        (COLOR_NAMES.iter())
            .position(|name| *name == self.color)
            .unwrap_or(GRAY)
    }

    pub fn filter(&self) -> Filter {
        let size = Size::between(self.min_lines, self.max_lines);
        let values = [
            self.state.map(Value::State),
            self.review.map(Value::Review),
            self.author.clone().map(Value::Author),
            self.label.clone().map(Value::Label),
            self.folder.clone().map(Value::Folder),
            self.base.clone().map(Value::Base),
            (size != Size::ANY).then_some(Value::Size(size)),
        ];
        let mut filter = Filter::of(values.into_iter().flatten());
        filter.text = self.text.clone().unwrap_or_default();
        filter
    }
}

#[cfg(test)]
mod tests;
