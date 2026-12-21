//! The user's settings file and each project's, as their text and as checked values, and every
//! declared setting.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
};

use gpui::{App, Global, SharedString, UpdateGlobal};
use serde::{Serialize, de::DeserializeOwned};
use toml_edit::{DocumentMut, Item, TableLike};

use crate::{AnySetting, Page, Scope};

#[derive(Default)]
pub struct Settings {
    /// Each setting with the page it's listed on.
    declared: Vec<(Page, &'static dyn AnySetting)>,
    /// Keys that a second setting tried to declare.
    clashes: BTreeSet<&'static str>,
    /// Keys of settings that only a project's file can set.
    per_project: HashSet<&'static str>,
    /// Tables a project's file keeps for their own readers, with what's wrong with a value.
    project_tables: Vec<(&'static str, CheckTable)>,
    /// The user's settings file, which applies everywhere.
    user: File,
    /// Each project's settings file, over the user's, by the project's id.
    projects: HashMap<usize, File>,
    /// Where edits go.
    editing: Scope,
    /// The actions at the foot of each select's menu, by the setting's key.
    actions: HashMap<&'static str, Vec<SelectAction>>,
}

/// Something a select's menu offers besides its choices, such as duplicating the theme it holds.
/// It's added by whoever can do it, which may be a crate that doesn't own the setting.
pub struct SelectAction {
    /// An icon's file name, such as `copy`.
    pub icon: &'static str,
    /// Its label for the select as it shows in a scope.
    pub label: fn(Scope, &App) -> SharedString,
    /// Runs it for the select as it shows in a scope.
    pub run: Rc<RunAction>,
}

type RunAction = dyn Fn(Scope, &mut App);

/// What's wrong with a table's value, if anything.
type CheckTable = fn(&toml::Value) -> Option<String>;

impl Global for Settings {}

/// The table a project's settings file names its repository in, which isn't a setting.
pub const PROJECT_TABLE: &str = "project";

/// A settings file's text, and the values in it that are valid for a declared setting, by dotted
/// key.
#[derive(Default)]
struct File {
    source: String,
    values: HashMap<&'static str, toml::Value>,
    /// The tables declared with `declare_project_table` that the file has.
    tables: HashMap<&'static str, toml::Value>,
}

/// How the settings and theme files report a value they can't use. `key` is its dotted path.
pub fn bad_value(key: &str, reason: impl std::fmt::Display) -> String {
    format!("`{key}` is ignored because its value is wrong: {reason}")
}

impl Settings {
    /// Adds `settings` to the ones the palette and the settings view list, on `page`. Call it
    /// before loading the file, so their keys are known. Declaring the same setting again, as a
    /// mock does in a running app, lists it once. When two settings share a key the first keeps
    /// it, and `load` reports the clash.
    pub fn declare(
        page: Page,
        settings: impl IntoIterator<Item = &'static dyn AnySetting>,
        cx: &mut App,
    ) {
        let store = cx.default_global::<Settings>();
        for setting in settings {
            match store.find(setting.key()) {
                None => store.declared.push((page, setting)),
                Some(known) if !std::ptr::addr_eq(known, setting) => {
                    store.clashes.insert(setting.key());
                }
                Some(_) => {}
            }
        }
    }

    /// Declares `settings` as [`Settings::declare`] does, as ones that only a project's file can
    /// set, such as a fact about a repository. They're only listed while a project's settings
    /// show, and the user's file reports them.
    pub fn declare_per_project(
        page: Page,
        settings: impl IntoIterator<Item = &'static dyn AnySetting>,
        cx: &mut App,
    ) {
        let settings: Vec<_> = settings.into_iter().collect();
        Self::declare(page, settings.iter().copied(), cx);
        let store = cx.global_mut::<Settings>();
        for setting in settings {
            // A clash leaves the key with the setting declared first.
            let known = store.find(setting.key());
            if known.is_some_and(|known| std::ptr::addr_eq(known, setting)) {
                store.per_project.insert(setting.key());
            }
        }
    }

    /// Declares `name` as a table a project's file keeps for its own reader, such as a list of
    /// `[[name]]` tables, so it isn't read as settings. A value that isn't a `T` is reported.
    pub fn declare_project_table<T: DeserializeOwned>(name: &'static str, cx: &mut App) {
        let store = cx.default_global::<Settings>();
        if store.project_tables.iter().all(|(known, _)| *known != name) {
            let check: CheckTable =
                |value| T::deserialize(value.clone()).err().map(|e| e.to_string());
            store.project_tables.push((name, check));
        }
    }

    /// Writes `value` as the table `name` in `project`'s file, starting the file when the project
    /// has none, and leaving the rest of it as it is. Returns false, writing nothing, while the
    /// file isn't valid TOML.
    pub fn set_project_table<T: Serialize>(
        project: usize,
        name: &'static str,
        value: &T,
        cx: &mut App,
    ) -> bool {
        let Ok(value) = toml::Value::try_from(value) else {
            return false;
        };
        let file = cx
            .default_global::<Settings>()
            .projects
            .entry(project)
            .or_default();
        if file.set_table(name, value) {
            Settings::update_global(cx, |_, _| {});
            return true;
        }
        false
    }

    /// The table `name` in `project`'s file, when it has one that's a `T`.
    pub fn project_table<T: DeserializeOwned>(&self, project: usize, name: &str) -> Option<T> {
        let value = self.projects.get(&project)?.tables.get(name)?;
        T::deserialize(value.clone()).ok()
    }

    /// Whether `setting` can be set in `scope`.
    pub fn applies(&self, setting: &dyn AnySetting, scope: Scope) -> bool {
        scope != Scope::Everywhere || !self.per_project.contains(setting.key())
    }

    /// Lists `action` at the foot of the menu of the select whose key is `key`.
    pub fn add_action(key: &'static str, action: SelectAction, cx: &mut App) {
        let store = cx.default_global::<Settings>();
        store.actions.entry(key).or_default().push(action);
    }

    pub fn actions(&self, key: &str) -> &[SelectAction] {
        self.actions.get(key).map_or(&[], Vec::as_slice)
    }

    /// Every declared setting with its page, in the order they were declared.
    pub fn declared(&self) -> impl Iterator<Item = (Page, &'static dyn AnySetting)> {
        self.declared.iter().copied()
    }

    pub fn find(&self, key: &str) -> Option<&'static dyn AnySetting> {
        self.declared()
            .map(|(_, setting)| setting)
            .find(|setting| setting.key() == key)
    }

    /// The user's file's text, with any changes made in the app.
    pub fn source(&self) -> &str {
        &self.user.source
    }

    /// The text of `project`'s file, with any changes made in the app, once it has one.
    pub fn project_source(&self, project: usize) -> Option<&str> {
        Some(&self.projects.get(&project)?.source)
    }

    /// Reads `source` as the user's settings file and returns what's wrong with it. When it isn't
    /// valid TOML, the values stay as they were.
    pub fn load(source: &str, cx: &mut App) -> Vec<String> {
        cx.default_global::<Settings>();
        Settings::update_global(cx, |settings, cx| {
            let mut problems: Vec<String> = settings
                .clashes
                .iter()
                .map(|key| format!("Two settings are declared with the key `{key}`"))
                .collect();
            let mut file = std::mem::take(&mut settings.user);
            problems.extend(settings.read(&mut file, source, Scope::Everywhere, cx));
            settings.user = file;
            problems
        })
    }

    /// Reads `source` as `project`'s settings file, over the user's, and returns what's wrong with
    /// it.
    pub fn load_project(project: usize, source: &str, cx: &mut App) -> Vec<String> {
        cx.default_global::<Settings>();
        Settings::update_global(cx, |settings, cx| {
            let mut file = settings.projects.remove(&project).unwrap_or_default();
            let problems = settings.read(&mut file, source, Scope::Project(project), cx);
            settings.projects.insert(project, file);
            problems
        })
    }

    /// The projects that have settings of their own, by id.
    pub fn projects(&self) -> impl Iterator<Item = usize> + '_ {
        self.projects.keys().copied()
    }

    /// Where edits go: everywhere, except while `edit_in` runs an edit in a project.
    pub fn editing(&self) -> Scope {
        self.editing
    }

    /// Runs `edit` with edits going to `scope`, then sends them back where they went before. A
    /// control showing a project's settings edits through it, so a palette toggle or the zoom
    /// keys never land in a project.
    pub fn edit_in<R>(scope: Scope, cx: &mut App, edit: impl FnOnce(&mut App) -> R) -> R {
        let before = cx.default_global::<Settings>().editing;
        let set = |scope, cx: &mut App| {
            if cx.global::<Settings>().editing != scope {
                Settings::update_global(cx, |settings, _| settings.editing = scope);
            }
        };
        set(scope, cx);
        let edited = edit(cx);
        set(before, cx);
        edited
    }

    /// Keeps `source` in `file`, the file of `scope`, and its values when it's valid TOML. A
    /// project's file names its repository in its `PROJECT_TABLE`, which is left out.
    fn read(&self, file: &mut File, source: &str, scope: Scope, cx: &App) -> Vec<String> {
        file.source = source.to_string();
        let mut problems = Vec::new();
        match source.parse::<toml::Table>() {
            Ok(mut table) => {
                file.tables.clear();
                if scope != Scope::Everywhere {
                    table.remove(PROJECT_TABLE);
                    for (name, check) in &self.project_tables {
                        let Some(value) = table.remove(*name) else {
                            continue;
                        };
                        match check(&value) {
                            Some(wrong) => problems.push(bad_value(name, wrong)),
                            None => {
                                file.tables.insert(name, value);
                            }
                        }
                    }
                }
                let mut values = HashMap::new();
                self.read_table(table, "", scope, &mut values, &mut problems, cx);
                if scope == Scope::Everywhere {
                    for key in &self.per_project {
                        if values.remove(key).is_some() {
                            problems.push(format!("`{key}` can only be set for a project"));
                        }
                    }
                }
                file.values = values;
            }
            Err(error) => problems.push(error.to_string()),
        }
        problems
    }

    /// `key`'s value as `scope` sees it: a project's own value, or else the user's.
    pub(crate) fn value(&self, scope: Scope, key: &str) -> Option<&toml::Value> {
        self.own_value(scope, key)
            .or_else(|| self.user.values.get(key))
    }

    /// The scope whose file gives `key` its value as `scope` reads it: a project's, when its own
    /// file sets it or only a project's can, else everywhere. An edit there changes the value `scope` shows.
    pub fn owner(&self, scope: Scope, key: &str) -> Scope {
        match self.own_value(scope, key) {
            Some(_) => scope,
            None if self.per_project.contains(key) => scope,
            None => Scope::Everywhere,
        }
    }

    /// `key`'s value in `scope`'s own file, without falling back to the user's.
    pub(crate) fn own_value(&self, scope: Scope, key: &str) -> Option<&toml::Value> {
        match scope {
            Scope::Everywhere => self.user.values.get(key),
            Scope::Project(project) => self.projects.get(&project)?.values.get(key),
        }
    }

    /// Sets `key` to `value`, or removes it for `None`, in `scope`'s file.
    pub(crate) fn edit(&mut self, scope: Scope, key: &'static str, value: Option<toml::Value>) {
        match scope {
            Scope::Everywhere => self.user.edit(key, value),
            Scope::Project(project) => self.projects.entry(project).or_default().edit(key, value),
        }
    }

    /// Adds the entries of `table` that are valid settings in `scope` to `values`, and reports the
    /// others in `problems`.
    fn read_table(
        &self,
        table: toml::Table,
        prefix: &str,
        scope: Scope,
        values: &mut HashMap<&'static str, toml::Value>,
        problems: &mut Vec<String>,
        cx: &App,
    ) {
        for (name, value) in table {
            let path = match prefix {
                "" => name.clone(),
                prefix => format!("{prefix}.{name}"),
            };
            // A quoted key with a dot in it is one key, and no setting has one.
            let setting = self.find(&path).filter(|_| !name.contains('.'));
            match (setting, value) {
                (Some(setting), value) => match setting.check(&value, scope, cx) {
                    Ok(()) => {
                        values.insert(setting.key(), value);
                    }
                    Err(reason) => problems.push(bad_value(&path, reason)),
                },
                (None, toml::Value::Table(table)) if !name.contains('.') => {
                    self.read_table(table, &path, scope, values, problems, cx);
                }
                (None, _) => problems.push(format!("`{path}` isn't a setting")),
            }
        }
    }
}

impl File {
    /// Sets the table `name` to `value` in the tables and in the text, removing it for an empty
    /// list. Returns false, changing nothing, while the text isn't valid TOML.
    fn set_table(&mut self, name: &'static str, value: toml::Value) -> bool {
        let Ok(mut document) = self.source.parse::<DocumentMut>() else {
            return false;
        };
        document.remove(name);
        let empty = value.as_array().is_some_and(Vec::is_empty);
        if empty {
            self.tables.remove(name);
        } else {
            let alone = toml::Table::from_iter([(name.to_string(), value.clone())]);
            let written = toml::to_string(&alone)
                .ok()
                .and_then(|text| text.parse::<DocumentMut>().ok());
            let Some(item) = written.and_then(|mut written| written.remove(name)) else {
                return false;
            };
            document.insert(name, item);
            self.tables.insert(name, value);
        }
        self.source = document.to_string();
        true
    }

    /// Sets `key` to `value`, or removes it for `None`, in the values and in the text. While the
    /// text isn't valid TOML the change stays in memory, so the file is left for the user to fix.
    fn edit(&mut self, key: &'static str, value: Option<toml::Value>) {
        match &value {
            Some(value) => self.values.insert(key, value.clone()),
            None => self.values.remove(key),
        };
        let Ok(mut document) = self.source.parse::<DocumentMut>() else {
            return;
        };
        let root = document.as_table_mut();
        match value {
            Some(value) => {
                if let Ok(value) = value.to_string().parse() {
                    write_item(root, key, value);
                }
            }
            None => {
                remove_item(root, key);
            }
        }
        self.source = document.to_string();
    }
}

/// Writes `value` at the dotted `key`, adding the tables it sits in and keeping the file's comments
/// and layout.
fn write_item(table: &mut dyn TableLike, key: &str, mut value: toml_edit::Value) {
    let Some((parent, rest)) = key.split_once('.') else {
        match table.get_mut(key).and_then(Item::as_value_mut) {
            Some(old) => {
                *value.decor_mut() = old.decor().clone();
                *old = value;
            }
            None => {
                table.insert(key, Item::Value(value));
            }
        }
        return;
    };
    if table.get(parent).and_then(Item::as_table_like).is_none() {
        table.insert(parent, toml_edit::table());
    }
    if let Some(child) = table.get_mut(parent).and_then(Item::as_table_like_mut) {
        write_item(child, rest, value);
    }
}

/// Removes the dotted `key`, and each table that leaves empty unless a comment sits on it. Returns
/// whether the key was there.
fn remove_item(table: &mut dyn TableLike, key: &str) -> bool {
    let Some((parent, rest)) = key.split_once('.') else {
        return table.remove(key).is_some();
    };
    let Some(child) = table.get_mut(parent).and_then(Item::as_table_like_mut) else {
        return false;
    };
    let removed = remove_item(child, rest);
    if removed && child.is_empty() && !has_comment(table, parent) {
        table.remove(parent);
    }
    removed
}

/// Whether a comment sits on the header or key of the entry `name`.
fn has_comment(table: &dyn TableLike, name: &str) -> bool {
    let item_decor = table.get(name).and_then(|item| match item {
        Item::Table(table) => Some(table.decor()),
        Item::Value(value) => Some(value.decor()),
        _ => None,
    });
    let key_decor = table.key(name).map(|key| key.leaf_decor());
    [item_decor, key_decor]
        .into_iter()
        .flatten()
        .flat_map(|decor| [decor.prefix(), decor.suffix()])
        .flatten()
        .any(|text| text.as_str().is_some_and(|text| text.contains('#')))
}

#[cfg(test)]
mod tests;
