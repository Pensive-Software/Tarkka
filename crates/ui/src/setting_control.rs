//! The control that changes a declared setting, built from what it shows now.

use std::rc::Rc;

use components::{
    Callback, FolderField, IconName, Opened, ScrollToChange, SegmentedControl, Select, Stepper,
    Toggle,
};
use gpui::{AnyElement, App, Context, SharedString, div, prelude::*};
use settings::{AnySetting, ControlState, EditTarget, Scope};
use strum::VariantArray;

use crate::{
    folder_dialog::ask_for_folder,
    popover::{self, Popover, PopoverHost},
    view_callback_with,
};

/// The menus of the dropdowns a view shows for settings, which the view keeps as one popover
/// open on a setting's key.
#[derive(Clone)]
pub(crate) struct SettingMenus {
    open: Option<(&'static str, Opened)>,
    open_on: Callback<&'static str>,
    close: Callback<()>,
}

impl SettingMenus {
    pub fn new<V: PopoverHost<&'static str>>(
        popover: &Popover<&'static str>,
        cx: &Context<V>,
    ) -> Self {
        Self {
            open: popover.shown().map(|(key, opened)| (*key, opened)),
            open_on: Rc::new(view_callback_with(cx, |view: &mut V, key, window, cx| {
                view.open_popover(key, window, cx)
            })),
            close: components::callback(popover::dismiss(cx)),
        }
    }

    fn select(&self, setting: &'static str, label: impl Into<SharedString>) -> Select {
        let opened = self
            .open
            .clone()
            .filter(|(key, _)| *key == setting)
            .map(|(_, opened)| opened);
        let open_on = self.open_on.clone();
        let close = self.close.clone();
        Select::new(setting, label)
            .opened(opened)
            .on_open(move |window, cx| open_on(setting, window, cx))
            .on_close(move |window, cx| close((), window, cx))
    }
}

/// The control for `setting`, whose `state` was read in `target.shown`. Using it changes the
/// setting, and so does the wheel once the pointer rests on a control with ordered values.
pub(crate) fn setting_control(
    setting: &'static dyn AnySetting,
    state: &ControlState,
    target: EditTarget,
    menus: &SettingMenus,
) -> AnyElement {
    let id = setting.key();
    let control = match state {
        ControlState::Toggle(on) => {
            return Toggle::new(id, *on)
                .on_change(move |_, _, cx| setting.step(1, target, cx))
                .into_any_element();
        }
        ControlState::Folder { label } => {
            return FolderField::new(id, label.clone())
                .on_click(move |_, cx| pick_folder(setting, target.edited, cx))
                .into_any_element();
        }
        // Too large to change here, so this says how long it is. Settings shows it in full.
        ControlState::List { entries, .. } => {
            let count = match entries.len() {
                0 => "None".to_owned(),
                1 => "1 entry".to_owned(),
                count => format!("{count} entries"),
            };
            return div().child(count).into_any_element();
        }
        ControlState::Segmented { labels, selected } => {
            SegmentedControl::new(id, labels.clone(), *selected)
                .on_select(move |index, _, cx| setting.choose(index, target, cx))
                .into_any_element()
        }
        ControlState::Select {
            label,
            options,
            selected,
            sections,
            actions,
        } => menus
            .select(id, label.clone())
            .options(options.clone(), *selected)
            .sections(sections.clone())
            .actions(
                actions
                    .iter()
                    .filter_map(|(icon, label)| Some((icon_named(icon)?, label.clone())))
                    .collect(),
            )
            .on_choose(move |index, _, cx| setting.choose(index, target, cx))
            .on_action(move |index, _, cx| setting.run_action(index, target, cx))
            .into_any_element(),
        ControlState::Stepper {
            label,
            can_decrease,
            can_increase,
        } => Stepper::new(id, label.clone())
            .limits(*can_decrease, *can_increase)
            .on_step(move |step, _, cx| setting.step_clamped(step, target, cx))
            .into_any_element(),
    };
    ScrollToChange::new(id, control)
        .on_step(move |step, _, cx| setting.step_clamped(step, target, cx))
        .into_any_element()
}

/// The icon whose file is called `name`, such as `copy`.
fn icon_named(name: &str) -> Option<IconName> {
    IconName::VARIANTS
        .iter()
        .copied()
        .find(|icon| <&str>::from(*icon) == name)
}

/// Asks for a folder with the system's dialog, then sets `setting` to it in `scope`. Closing the
/// dialog leaves the setting as it was.
pub(crate) fn pick_folder(setting: &'static dyn AnySetting, scope: Scope, cx: &mut App) {
    let picked = ask_for_folder("Choose", cx);
    cx.spawn(async move |cx| {
        if let Some(folder) = picked.await {
            cx.update(|cx| setting.pick_folder(folder, scope, cx));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests;
