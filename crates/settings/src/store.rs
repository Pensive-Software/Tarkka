//! The user's settings file and each project's, as their text and as checked values, and every
//! declared setting.

use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use gpui::{App, Global, SharedString, UpdateGlobal};
use serde::{Serialize, de::DeserializeOwned};
use toml_edit::{DocumentMut, Item, TableLike};

use crate::{AnySetting, Category, EditTarget, Page, ProjectId, Scope, Scopes};

#[derive(Default)]
pub struct Settings {
    declared: Vec<Declared>,
    /// Keys that a second setting tried to declare.
    clashes: BTreeSet<&'static str>,
    /// Keys that settings had before, each with the key it has now.
    renamed: Vec<(&'static str, &'static str)>,
    /// Tables whose settings come and go, where one that isn't declared isn't a mistake.
    open_tables: Vec<&'static str>,
    /// Tables a project's file keeps for their own readers, with what's wrong with a value.
    project_tables: Vec<(&'static str, CheckTable)>,
    /// The user's settings file, which applies everywhere.
    user: File,
    /// Each project's settings file, over the user's.
    projects: HashMap<ProjectId, File>,
    /// Keyed by the setting's key.
    actions: HashMap<&'static str, Vec<SelectAction>>,
}

struct Declared {
    page: Page,
    setting: &'static dyn AnySetting,
    /// Whose files can set it.
    scopes: Scopes,
}

/// Something a select's menu offers besides its choices, such as duplicating the theme it holds.
/// It's added by whoever can do it, which may be a crate that doesn't own the setting.
pub struct SelectAction {
    /// An icon's file name, such as `copy`.
    pub icon: &'static str,
    /// Its label for the select as it shows in a scope.
    pub label: fn(Scope, &App) -> SharedString,
    pub run: Rc<RunAction>,
}

type RunAction = dyn Fn(EditTarget, &mut App);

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
        cx.default_global::<Settings>()
            .add(page, Scopes::Both, settings);
    }

    /// Declares `settings` as [`Settings::declare`] does, as ones that only a project's file can
    /// set, such as a fact about a repository. They're only listed while a project's settings
    /// show, and the user's file reports them.
    pub fn declare_per_project(
        page: Page,
        settings: impl IntoIterator<Item = &'static dyn AnySetting>,
        cx: &mut App,
    ) {
        cx.default_global::<Settings>()
            .add(page, Scopes::ProjectOnly, settings);
    }

    /// Lists `cards` in `category` instead of the settings declared in it, each with whose files
    /// can set it, and reads their values from the files loaded, for settings that come and go
    /// while Tarkka runs. Returns what's wrong with those files that wasn't before, such as a
    /// value a new setting can't have.
    pub fn replace(
        category: &'static Category,
        cards: impl IntoIterator<Item = (Page, Scopes, Vec<&'static dyn AnySetting>)>,
        cx: &mut App,
    ) -> Vec<String> {
        cx.default_global::<Settings>();
        Settings::update_global(cx, |settings, cx| {
            let before = settings.read_again(cx);
            settings
                .declared
                .retain(|known| known.page.category != category);
            for (page, scopes, card) in cards {
                settings.add(page, scopes, card);
            }
            let mut problems = settings.read_again(cx);
            // The rest was said when each file was loaded.
            problems.retain(|problem| !before.contains(problem));
            problems
        })
    }

    /// Reads each file's text again, as after what's declared changed, and returns what's wrong
    /// with them.
    fn read_again(&mut self, cx: &App) -> Vec<String> {
        let mut file = std::mem::take(&mut self.user);
        let source = file.source.clone();
        let mut problems = self.read(&mut file, &source, Scope::Everywhere, cx);
        self.user = file;
        for project in self.projects.keys().copied().collect::<Vec<_>>() {
            let mut file = self.projects.remove(&project).unwrap_or_default();
            let source = file.source.clone();
            problems.extend(self.read(&mut file, &source, Scope::Project(project), cx));
            self.projects.insert(project, file);
        }
        problems
    }

    /// Reads the table `name` without reporting settings in it that aren't declared, which might
    /// be one day, such as those of a plugin that isn't installed now.
    pub fn declare_open_table(name: &'static str, cx: &mut App) {
        let store = cx.default_global::<Settings>();
        if !store.open_tables.contains(&name) {
            store.open_tables.push(name);
        }
    }

    /// Reads `old`, a key from an earlier version of Tarkka, as `new`. Changing the setting
    /// leaves only the new key in the file.
    pub fn declare_renamed(old: &'static str, new: &'static str, cx: &mut App) {
        let store = cx.default_global::<Settings>();
        if !store.renamed.contains(&(old, new)) {
            store.renamed.push((old, new));
        }
    }

    fn add(
        &mut self,
        page: Page,
        scopes: Scopes,
        settings: impl IntoIterator<Item = &'static dyn AnySetting>,
    ) {
        for setting in settings {
            match self.find(setting.key()) {
                None => self.declared.push(Declared {
                    page,
                    setting,
                    scopes,
                }),
                Some(known) if !std::ptr::addr_eq(known, setting) => {
                    self.clashes.insert(setting.key());
                }
                Some(_) => {}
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

    /// Returns false, writing nothing, while the file isn't valid TOML.
    pub fn set_project_table<T: Serialize>(
        project: ProjectId,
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
    pub fn project_table<T: DeserializeOwned>(&self, project: ProjectId, name: &str) -> Option<T> {
        let value = self.projects.get(&project)?.tables.get(name)?;
        T::deserialize(value.clone()).ok()
    }

    pub fn applies(&self, setting: &dyn AnySetting, scope: Scope) -> bool {
        match self.scopes(setting.key()) {
            Some(Scopes::ProjectOnly) => scope != Scope::Everywhere,
            Some(Scopes::EverywhereOnly) => scope == Scope::Everywhere,
            Some(Scopes::Both) | None => true,
        }
    }

    fn is_per_project(&self, key: &str) -> bool {
        self.scopes(key) == Some(Scopes::ProjectOnly)
    }

    fn scopes(&self, key: &str) -> Option<Scopes> {
        let known = (self.declared.iter()).find(|known| known.setting.key() == key)?;
        Some(known.scopes)
    }

    /// Keyed by the select's setting.
    pub fn add_action(key: &'static str, action: SelectAction, cx: &mut App) {
        let store = cx.default_global::<Settings>();
        store.actions.entry(key).or_default().push(action);
    }

    pub fn actions(&self, key: &str) -> &[SelectAction] {
        self.actions.get(key).map_or(&[], Vec::as_slice)
    }

    /// Yields them in the order they were declared.
    pub fn declared(&self) -> impl Iterator<Item = (Page, &'static dyn AnySetting)> {
        self.declared
            .iter()
            .map(|known| (known.page, known.setting))
    }

    pub fn find(&self, key: &str) -> Option<&'static dyn AnySetting> {
        self.declared()
            .map(|(_, setting)| setting)
            .find(|setting| setting.key() == key)
    }

    /// Includes any changes made in the app.
    pub fn source(&self) -> &str {
        &self.user.source
    }

    /// Includes any changes made in the app. `None` until the project has a file.
    pub fn project_source(&self, project: ProjectId) -> Option<&str> {
        Some(&self.projects.get(&project)?.source)
    }

    /// Returns what's wrong with `source`. When it isn't valid TOML, the values stay as they were.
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

    /// Does what [`Settings::load`] does, for the project's file.
    pub fn load_project(project: ProjectId, source: &str, cx: &mut App) -> Vec<String> {
        cx.default_global::<Settings>();
        Settings::update_global(cx, |settings, cx| {
            let mut file = settings.projects.remove(&project).unwrap_or_default();
            let problems = settings.read(&mut file, source, Scope::Project(project), cx);
            settings.projects.insert(project, file);
            problems
        })
    }

    pub fn projects(&self) -> impl Iterator<Item = ProjectId> + '_ {
        self.projects.keys().copied()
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
            None if self.is_per_project(key) => scope,
            None => Scope::Everywhere,
        }
    }

    /// Doesn't fall back to the user's settings.
    pub(crate) fn own_value(&self, scope: Scope, key: &str) -> Option<&toml::Value> {
        match scope {
            Scope::Everywhere => self.user.values.get(key),
            Scope::Project(project) => self.projects.get(&project)?.values.get(key),
        }
    }

    pub(crate) fn edit(&mut self, scope: Scope, key: &'static str, value: Option<toml::Value>) {
        let file = match scope {
            Scope::Everywhere => &mut self.user,
            Scope::Project(project) => self.projects.entry(project).or_default(),
        };
        // It would come back when the new key's removed.
        for (old, _) in self.renamed.iter().filter(|(_, new)| *new == key) {
            file.edit(old, None);
        }
        file.edit(key, value);
    }

    fn is_in_open_table(&self, path: &str) -> bool {
        (path.split_once('.')).is_some_and(|(table, _)| self.open_tables.contains(&table))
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
            let renamed = self.renamed.iter().find(|(old, _)| *old == path);
            let key = renamed.map_or(path.as_str(), |(_, new)| new);
            let setting = self.find(key).filter(|_| !name.contains('.'));
            match (setting, value) {
                (Some(setting), value) => match setting.check(&value, scope, cx) {
                    Ok(()) if !self.applies(setting, scope) => {
                        problems.push(match scope {
                            Scope::Everywhere => format!("`{path}` can only be set for a project"),
                            Scope::Project(_) => {
                                format!("`{path}` can't be set for one project")
                            }
                        });
                    }
                    // Both can be there, and only the new one counts.
                    Ok(()) if renamed.is_some() => {
                        values.entry(setting.key()).or_insert(value);
                    }
                    Ok(()) => {
                        values.insert(setting.key(), value);
                    }
                    Err(reason) => problems.push(bad_value(&path, reason)),
                },
                (None, toml::Value::Table(table)) if !name.contains('.') => {
                    self.read_table(table, &path, scope, values, problems, cx);
                }
                (None, _) if self.is_in_open_table(&path) => {}
                (None, _) => problems.push(format!("`{path}` isn't a setting")),
            }
        }
    }
}

impl File {
    /// Sets the table `name` to `value` in the tables and in the text, removing it for an empty
    /// one. Returns false, changing nothing, while the text isn't valid TOML.
    fn set_table(&mut self, name: &'static str, value: toml::Value) -> bool {
        let Ok(mut document) = self.source.parse::<DocumentMut>() else {
            return false;
        };
        document.remove(name);
        let empty = match &value {
            toml::Value::Array(list) => list.is_empty(),
            toml::Value::Table(table) => table.is_empty(),
            _ => false,
        };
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

/// Adds the tables the dotted `key` sits in, and keeps the file's comments and layout.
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
