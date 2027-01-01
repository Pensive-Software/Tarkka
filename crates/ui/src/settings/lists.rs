//! Settings that hold a list: the entries under the setting's name, and the field a new one is typed
//! into, which opens under them.

use std::path::Path;

use components::{Button, ButtonStyle, Callback, EntryList, IconName, Kbd, RunField};
use gpui::{AnyElement, App, Context, Entity, Focusable, SharedString, Window, div, prelude::*};
use model::{ProjectId, Projects};
use settings::{AnySetting, ControlState, Scope};

use super::{AddEntry, CloseField, SettingsView};
use crate::{folder_dialog::ask_for_paths, text_input::TextInput, view_callback_with};

/// Where the field's keys work.
pub(super) const CONTEXT: &str = "SettingEntry";

/// The field that's open, and the setting it's for.
pub(super) struct Adding {
    setting: &'static dyn AnySetting,
    scope: Scope,
    input: Entity<TextInput>,
    /// Whether the keyboard is in the field, as of the last render.
    focused: bool,
}

/// What the rows of lists need of the view.
pub(super) struct Lists {
    open: Option<(&'static str, Scope, Entity<TextInput>, bool)>,
    open_on: Callback<(&'static dyn AnySetting, Scope)>,
    pick: Callback<bool>,
}

impl Lists {
    pub fn new(view: &SettingsView, cx: &Context<SettingsView>) -> Self {
        let open = view.adding.as_ref();
        Self {
            open: open.map(|it| (it.setting.key(), it.scope, it.input.clone(), it.focused)),
            open_on: std::rc::Rc::new(view_callback_with(
                cx,
                |view: &mut SettingsView, (setting, scope), window, cx| {
                    view.open_field(setting, scope, window, cx)
                },
            )),
            pick: std::rc::Rc::new(view_callback_with(
                cx,
                |view: &mut SettingsView, folders, _, cx| view.pick_entries(folders, cx),
            )),
        }
    }

    /// The button beside `setting`'s name and what's under it, when it holds a list, as `state`
    /// says it does in `scope`.
    pub fn row(
        &self,
        setting: &'static dyn AnySetting,
        state: &ControlState,
        scope: Scope,
    ) -> Option<(AnyElement, Option<EntryList>)> {
        let ControlState::List { entries, paths } = state else {
            return None;
        };
        let field = (self.open.as_ref())
            .filter(|(key, open_in, ..)| *key == setting.key() && *open_in == scope);
        let open_on = self.open_on.clone();
        let add = Button::new(("add", 0_usize), "Add…")
            .style(ButtonStyle::Secondary)
            .small()
            .on_click(move |window, cx| open_on((setting, scope), window, cx));
        let add = div()
            .debug_selector(move || format!("add-to-{}", setting.key()))
            .child(add)
            .into_any_element();
        if entries.is_empty() && field.is_none() {
            return Some((add, None));
        }
        let shown: Vec<SharedString> = entries.iter().map(|entry| entry.clone().into()).collect();
        let entries = entries.clone();
        let mut list = EntryList::new("entries", shown).on_remove(move |index, _, cx| {
            let mut entries = entries.clone();
            entries.remove(index);
            setting.set_entries(entries, scope, cx);
        });
        if let Some((_, _, input, focused)) = field {
            let field = RunField {
                input: div()
                    .flex_1()
                    .min_w_0()
                    .key_context(CONTEXT)
                    .debug_selector(|| "setting-field".into())
                    .child(input.clone())
                    .into_any_element(),
                focused: *focused,
                refused: false,
            };
            list = list.field(field, self.below(*paths));
        }
        Some((add, Some(list)))
    }

    /// Under the field: the keys it takes, and for paths, the dialogs that pick them.
    fn below(&self, paths: bool) -> AnyElement {
        let pick = |id: &'static str, label: &'static str, icon: IconName, folders: bool| {
            let pick = self.pick.clone();
            let button = Button::new(id, label)
                .icon(icon)
                .style(ButtonStyle::Secondary)
                .small()
                .on_click(move |window, cx| pick(folders, window, cx));
            div().debug_selector(move || id.into()).child(button)
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(Kbd::new("Enter"))
            .child("adds it")
            .child(div().w_2())
            .child(Kbd::new("Esc"))
            .child("closes this")
            .when(paths, |below| {
                below
                    .child(div().flex_1())
                    .child(pick("pick-files", "Files…", IconName::File, false))
                    .child(pick("pick-folders", "Folders…", IconName::Folder, true))
            })
            .into_any_element()
    }
}

impl SettingsView {
    /// Opens the field to add to `setting`'s list, with the keyboard in it.
    pub(super) fn open_field(
        &mut self,
        setting: &'static dyn AnySetting,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = matches!(
            setting.state(scope, cx),
            ControlState::List { paths: true, .. }
        );
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            let placeholder = if paths {
                "A path in the project, or anywhere on this machine"
            } else {
                "What to add"
            };
            input.set_placeholder(placeholder, cx);
            input
        });
        window.focus(&input.focus_handle(cx), cx);
        self.adding = Some(Adding {
            setting,
            scope,
            input,
            focused: true,
        });
        cx.notify();
    }

    /// Notes whether the keyboard is in the field, before it's drawn.
    pub(super) fn track_field(&mut self, window: &Window, cx: &App) {
        if let Some(adding) = &mut self.adding {
            adding.focused = adding.input.focus_handle(cx).is_focused(window);
        }
    }

    /// Adds what's typed, and leaves the field open for another.
    pub(super) fn add_entry(&mut self, _: &AddEntry, _: &mut Window, cx: &mut Context<Self>) {
        let Some(adding) = &self.adding else { return };
        let (setting, scope) = (adding.setting, adding.scope);
        let typed = adding.input.read(cx).text().trim().to_owned();
        if typed.is_empty() {
            return;
        }
        adding.input.update(cx, |input, cx| input.set_text("", cx));
        add_entries(setting, scope, [typed], cx);
        cx.notify();
    }

    pub(super) fn close_field(
        &mut self,
        _: &CloseField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adding = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Asks for files or `folders` and adds those picked to the list that's open now, whichever is
    /// by the time they are.
    fn pick_entries(&mut self, folders: bool, cx: &mut Context<Self>) {
        let Some(Adding { setting, scope, .. }) = self.adding else {
            return;
        };
        let picked = ask_for_paths(folders, cx);
        cx.spawn(async move |view, cx| {
            let picked = picked.await;
            view.update(cx, |view, cx| {
                let project = match scope {
                    Scope::Project(project) => Some(project),
                    _ => None,
                };
                let projects = view.projects.read(cx);
                let entries: Vec<_> = (picked.iter())
                    .map(|path| entry_for(path, project, projects))
                    .collect();
                add_entries(setting, scope, entries, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// Adds those of `entries` that `setting` hasn't got yet in `scope`.
fn add_entries(
    setting: &'static dyn AnySetting,
    scope: Scope,
    entries: impl IntoIterator<Item = String>,
    cx: &mut App,
) {
    let ControlState::List {
        entries: mut all, ..
    } = setting.state(scope, cx)
    else {
        return;
    };
    for entry in entries {
        if !all.contains(&entry) {
            all.push(entry);
        }
    }
    setting.set_entries(all, scope, cx);
}

/// How a setting names `path`: one in a worktree of `project`, whose setting it is, by where it is
/// in there, so it's found in each of them.
fn entry_for(path: &Path, project: Option<ProjectId>, projects: &Projects) -> String {
    let repository =
        (project.and_then(|project| projects.project(project))).map(|project| &project.repository);
    let inside = repository.and_then(|repository| {
        let roots = (repository.worktrees.iter()).map(|worktree| worktree.path.as_path());
        (roots.chain([repository.root.as_path()]))
            .filter_map(|root| path.strip_prefix(root).ok())
            // A worktree can be in another.
            .min_by_key(|inside| inside.as_os_str().len())
            .filter(|inside| !inside.as_os_str().is_empty())
    });
    match inside {
        Some(inside) => inside.to_string_lossy().replace('\\', "/"),
        None => path.to_string_lossy().into_owned(),
    }
}
