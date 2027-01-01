//! One setting: its key in the file, what the palette and settings window show for it, and how
//! its value is read and changed.

use std::path::{Path, PathBuf};

use gpui::{App, SharedString, UpdateGlobal, Window};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned, de::Error as _};

use crate::{EditTarget, ProjectId, Scope, Settings};

/// A group of pages, such as Appearance, declared as a `static` in the crate that owns it.
#[derive(Debug, PartialEq, Eq)]
pub struct Category {
    name: &'static str,
    description: &'static str,
    scopes: Scopes,
}

/// Whose settings a category shows, or whose files can set a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scopes {
    Both,
    ProjectOnly,
    /// Only everyone's, whichever way the view is switched, for what's about the machine rather
    /// than a project, such as what plugins may read.
    EverywhereOnly,
}

impl Category {
    /// Every category shows a description under its name, so an empty one fails to compile.
    ///
    /// ```compile_fail
    /// static PLUGINS: settings::Category = settings::Category::new("Plugins", "");
    /// ```
    pub const fn new(name: &'static str, description: &'static str) -> Self {
        assert!(
            !description.is_empty(),
            "a settings category needs a description"
        );
        Self {
            name,
            description,
            scopes: Scopes::Both,
        }
    }

    /// Shows the project's settings whichever way the settings view is switched, and isn't
    /// listed without a project.
    pub const fn project_only(mut self) -> Self {
        self.scopes = Scopes::ProjectOnly;
        self
    }

    /// Shows everyone's settings whichever way the settings view is switched.
    pub const fn everywhere_only(mut self) -> Self {
        self.scopes = Scopes::EverywhereOnly;
        self
    }

    pub const fn name(&self) -> &'static str {
        self.name
    }

    pub const fn description(&self) -> &'static str {
        self.description
    }

    pub const fn scopes(&self) -> Scopes {
        self.scopes
    }

    /// The scope the category shows while the settings view is switched to `chosen` in a window
    /// showing `project`, or `None` when it has nothing to show there.
    pub fn shown_in(&self, chosen: Scope, project: Option<ProjectId>) -> Option<Scope> {
        match self.scopes {
            Scopes::Both => Some(chosen),
            Scopes::ProjectOnly => project.map(Scope::Project),
            Scopes::EverywhereOnly => Some(Scope::Everywhere),
        }
    }
}

/// Where a setting is listed: a category, such as Appearance, and a page within it, such as Fonts,
/// and the card on that page when it has more than one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub category: &'static Category,
    pub name: &'static str,
    /// The label over a card of its own, such as the settings of one server, or `None` for the
    /// page's first card.
    pub card: Option<&'static str>,
}

impl Page {
    pub const fn new(category: &'static Category, name: &'static str) -> Self {
        Self {
            category,
            name,
            card: None,
        }
    }

    /// Puts the settings on this page in a card of their own.
    pub const fn card(mut self, label: &'static str) -> Self {
        self.card = Some(label);
        self
    }
}

/// A setting, declared as a `static` in the crate that reads it.
pub struct Setting<T: 'static> {
    /// Its dotted path in `settings.toml`, like `palette.show_tabs`.
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub default: T,
    pub control: Control<T>,
}

/// Lists a control's choices for a scope, so a project can offer its own, such as the themes it
/// shares.
///
/// `Settings::load` calls it while other settings still read as their defaults, so the values it
/// lists can't depend on another setting. Their labels and order can.
pub type Choices<T> = &'static (dyn Fn(Scope, &App) -> Vec<Choice<T>> + Sync);

/// How a setting is changed, and which values the file can give it: only the control's choices,
/// except for [`Control::OpenSelect`], [`Control::Folder`] and [`Control::List`].
pub enum Control<T: 'static> {
    /// Two values to flip between, off first. [`Control::Toggle`] is this for a `bool`.
    Switch(fn(Scope, &App) -> [Choice<T>; 2]),
    /// Two to four short choices side by side.
    Segmented(Choices<T>),
    /// A longer list of choices.
    Select(Choices<T>),
    /// A select whose list can't name every value. The file can hold one that isn't listed, such
    /// as an installed font, and the control shows it as written.
    OpenSelect(Choices<T>),
    /// Ordered choices stepped through one at a time, stopping at either end.
    Stepper(Choices<T>),
    /// A folder, picked with the system's folder dialog. `pick` makes the value for the folder
    /// picked, and `unset` names what the default stands for in a scope, such as the folder it
    /// falls back to. The file can hold any value of the setting's type.
    Folder {
        pick: fn(PathBuf) -> T,
        unset: fn(Scope, &App) -> SharedString,
    },
    /// Any number of entries the user types, added and removed one at a time. The file can hold any
    /// value of the setting's type. [`Control::Strings`] and [`Control::Paths`] are this for a list
    /// of strings.
    List {
        /// Whether they're files and folders, which the control also picks with the system's dialog.
        paths: bool,
        entries: fn(&T) -> Vec<String>,
        set: fn(Vec<String>) -> T,
    },
}

#[expect(
    non_upper_case_globals,
    reason = "declarations name them the way they name the other controls"
)]
impl Control<Vec<String>> {
    /// Text of any kind, such as arguments.
    pub const Strings: Self = Self::List {
        paths: false,
        entries: Vec::clone,
        set: |entries| entries,
    };
    /// Files and folders, each relative to a project's worktree or a whole path.
    pub const Paths: Self = Self::List {
        paths: true,
        entries: Vec::clone,
        set: |entries| entries,
    };
}

/// The value of a [`Control::Folder`] setting: an absolute path, since a relative one would depend
/// on where Tarkka was started.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Folder(PathBuf);

impl Folder {
    /// For [`Control::Folder`]'s `pick`, which the system's dialog gives an absolute path.
    pub fn picked(path: PathBuf) -> Option<Self> {
        Some(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Folder {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let path = PathBuf::deserialize(deserializer)?;
        if !path.is_absolute() {
            return Err(D::Error::custom("it must be an absolute path"));
        }
        Ok(Self(path))
    }
}

impl Control<bool> {
    /// On or off. Only a `bool` setting can use it, so this fails to compile:
    ///
    /// ```compile_fail
    /// static STEPS: settings::Setting<u32> = settings::Setting {
    ///     key: "steps",
    ///     name: "Steps",
    ///     description: "",
    ///     default: 0,
    ///     control: settings::Control::Toggle,
    /// };
    /// ```
    #[expect(
        non_upper_case_globals,
        reason = "declarations name it the way they name the other controls"
    )]
    pub const Toggle: Self =
        Self::Switch(|_, _| [Choice::new(false, "Off"), Choice::new(true, "On")]);
}

#[derive(Clone)]
pub struct Choice<T> {
    pub value: T,
    pub label: SharedString,
    also: Option<T>,
    section: Option<SharedString>,
    note: Option<Note>,
    only_in: Option<Scope>,
}

/// A line a setting's row shows under its description while the setting holds a choice.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Info(SharedString),
    /// `label`, then a link that opens `path` in the file manager.
    File {
        label: SharedString,
        path: PathBuf,
    },
    Warning(SharedString),
}

impl<T> Choice<T> {
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            also: None,
            section: None,
            note: None,
            only_in: None,
        }
    }

    /// Lists the choice under `name` in a select's menu, with the choices after it that share it.
    pub fn section(mut self, name: impl Into<SharedString>) -> Self {
        self.section = Some(name.into());
        self
    }

    /// Makes the choice only make sense in `scope`, such as a project's own theme, so picking it
    /// always sets it there, whatever the control's target.
    pub fn only_in(mut self, scope: Scope) -> Self {
        self.only_in = Some(scope);
        self
    }

    /// Something worth knowing about this choice, which the setting's row shows while it's held.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(Note::Info(note.into()));
        self
    }

    /// Where the file behind this choice is, which the setting's row links to while it's held.
    pub fn file_note(mut self, label: impl Into<SharedString>, path: PathBuf) -> Self {
        self.note = Some(Note::File {
            label: label.into(),
            path,
        });
        self
    }

    /// What holding this choice costs, which the setting's row shows while it's held.
    pub fn warning(mut self, warning: impl Into<SharedString>) -> Self {
        self.note = Some(Note::Warning(warning.into()));
        self
    }

    /// Picking the choice still sets [`Choice::value`].
    pub fn also(mut self, value: T) -> Self {
        self.also = Some(value);
        self
    }

    fn values(&self) -> impl Iterator<Item = &T> {
        std::iter::once(&self.value).chain(&self.also)
    }
}

impl<T: PartialEq> Choice<T> {
    fn holds(&self, value: &T) -> bool {
        self.values().any(|held| held == value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlState {
    Toggle(bool),
    Segmented {
        labels: Vec<SharedString>,
        selected: Option<usize>,
    },
    Select {
        label: SharedString,
        options: Vec<SharedString>,
        selected: Option<usize>,
        /// Section names, each with the index of the first option under it.
        sections: Vec<(usize, SharedString)>,
        /// The actions at the foot of the menu, as their icon and label.
        actions: Vec<(&'static str, SharedString)>,
    },
    Stepper {
        label: SharedString,
        can_decrease: bool,
        can_increase: bool,
    },
    /// The folder, or what the default stands for.
    Folder {
        label: SharedString,
    },
    List {
        entries: Vec<String>,
        /// Whether they're files and folders.
        paths: bool,
    },
}

impl<T: Clone + PartialEq + Serialize + DeserializeOwned + Sync> Setting<T> {
    /// The value for the project `window` shows: the project's, else the user's, else the default
    /// when neither sets a valid one.
    pub fn get(&self, window: &Window, cx: &App) -> T {
        self.get_in(Scope::of(window, cx), cx)
    }

    pub fn get_in(&self, scope: Scope, cx: &App) -> T {
        cx.try_global::<Settings>()
            .and_then(|settings| settings.value(scope, self.key))
            .and_then(|value| value.clone().try_into().ok())
            .unwrap_or_else(|| self.default.clone())
    }

    /// What the value falls back to in `scope` when its own file doesn't set it.
    fn underneath(&self, scope: Scope, cx: &App) -> T {
        match scope {
            Scope::Everywhere => self.default.clone(),
            Scope::Project(_) => self.get_in(Scope::Everywhere, cx),
        }
    }

    /// Changes everyone's value, as [`Setting::set_in`] does.
    pub fn set(&self, value: T, cx: &mut App) {
        self.set_in(value, Scope::Everywhere, cx);
    }

    /// Changes the value in `scope`'s file. Setting what it would fall back to removes the key, so
    /// each file only holds changes. A value TOML can't hold, such as `None`, removes it too.
    pub fn set_in(&self, value: T, scope: Scope, cx: &mut App) {
        let value = (value != self.underneath(scope, cx))
            .then(|| toml::Value::try_from(value).ok())
            .flatten();
        cx.default_global::<Settings>();
        Settings::update_global(cx, |settings, _| settings.edit(scope, self.key, value));
    }

    /// What a control shows for `value` in `scope`: a choice's label, or the value as written.
    fn label(&self, value: &T, scope: Scope, cx: &App) -> SharedString {
        if let Control::Folder { unset, .. } = self.control
            && *value == self.default
        {
            return unset(scope, cx);
        }
        if let Control::List { entries, .. } = self.control {
            let entries = entries(value);
            return if entries.is_empty() {
                "none".into()
            } else {
                entries.join(", ").into()
            };
        }
        match self
            .choices(scope, cx)
            .into_iter()
            .find(|choice| choice.holds(value))
        {
            Some(choice) => choice.label,
            None => match toml::Value::try_from(value) {
                Ok(toml::Value::String(text)) => text.into(),
                Ok(value) => value.to_string().into(),
                Err(_) => SharedString::default(),
            },
        }
    }

    fn choices(&self, scope: Scope, cx: &App) -> Vec<Choice<T>> {
        match &self.control {
            Control::Switch(choices) => choices(scope, cx).into(),
            Control::Segmented(choices)
            | Control::Select(choices)
            | Control::OpenSelect(choices)
            | Control::Stepper(choices) => choices(scope, cx),
            Control::Folder { .. } | Control::List { .. } => Vec::new(),
        }
    }

    /// Moves `step` choices over, around the ends when `wrap` is set. It passes over choices that
    /// only make sense in another scope than the edited one, so stepping never moves where the
    /// setting is set. Stopped at an end, it leaves a setting nobody set unset.
    fn move_by(&self, step: isize, wrap: bool, target: EditTarget, cx: &mut App) {
        let EditTarget { shown, edited } = target;
        let value = self.get_in(edited, cx);
        let mut choices = self.choices(shown, cx);
        choices.retain(|choice| choice.only_in.is_none_or(|scope| scope == edited));
        if choices.is_empty() {
            return;
        }
        let last = choices.len() as isize - 1;
        let index = match choices.iter().position(|choice| choice.holds(&value)) {
            Some(index) if wrap => (index as isize + step).rem_euclid(last + 1),
            Some(index) => (index as isize + step).clamp(0, last),
            None => 0,
        };
        let choice = choices.swap_remove(index as usize);
        if !choice.holds(&value) {
            self.set_in(choice.value, edited, cx);
        }
    }
}

/// Where each run of choices sharing a section starts.
fn sections<T>(choices: &[Choice<T>]) -> Vec<(usize, SharedString)> {
    let mut sections: Vec<(usize, SharedString)> = Vec::new();
    for (index, choice) in choices.iter().enumerate() {
        let previous = index
            .checked_sub(1)
            .and_then(|index| choices[index].section.as_ref());
        if let Some(section) = &choice.section
            && previous != Some(section)
        {
            sections.push((index, section.clone()));
        }
    }
    sections
}

/// A setting of any type, for listing settings and changing them from a control.
pub trait AnySetting: Sync {
    fn key(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn state(&self, scope: Scope, cx: &App) -> ControlState;
    /// Flips a toggle, or moves `step` of the choices its control shows over. A stepper stops at
    /// either end, and the others wrap around.
    fn step(&self, step: isize, target: EditTarget, cx: &mut App);
    /// Like [`AnySetting::step`], but every control stops at the first and last choice.
    fn step_clamped(&self, step: isize, target: EditTarget, cx: &mut App);
    /// Picks the choice at `index` of those its control shows.
    fn choose(&self, index: usize, target: EditTarget, cx: &mut App);
    /// Sets a folder control to `folder` in `scope`. Other controls ignore it.
    fn pick_folder(&self, folder: PathBuf, scope: Scope, cx: &mut App);
    /// Gives a list control `entries` in `scope`. Other controls ignore it.
    fn set_entries(&self, entries: Vec<String>, scope: Scope, cx: &mut App);
    /// What the value falls back to in `scope`, as a label, when that scope's own file changes it.
    fn changed_from(&self, scope: Scope, cx: &App) -> Option<SharedString>;
    /// The note of the choice the setting holds in `scope`, if it has one.
    fn note(&self, scope: Scope, cx: &App) -> Option<Note>;
    /// Runs the action at `index` at the foot of a select's menu.
    fn run_action(&self, index: usize, target: EditTarget, cx: &mut App);
    /// Goes back to what the value falls back to in `scope`, which removes the key from its file.
    fn reset(&self, scope: Scope, cx: &mut App);
    /// Whether `scope`'s file can give this setting `value`, and why not.
    fn check(&self, value: &toml::Value, scope: Scope, cx: &App) -> Result<(), String>;
    /// Whether the settings view and the palette list it in `scope`, which a setting that only
    /// matters while another holds a value, such as a server's options while it's chosen, isn't
    /// otherwise. Its value still reads and checks the same.
    fn shown(&self, _scope: Scope, _cx: &App) -> bool {
        true
    }
}

pub type ShownIn = Box<dyn Fn(Scope, &App) -> bool + Send + Sync>;

/// A setting the settings view and the palette only list while `when` holds in a scope.
pub struct ShownWhen<S: 'static> {
    pub setting: &'static S,
    pub when: ShownIn,
}

impl<S: AnySetting> AnySetting for ShownWhen<S> {
    fn key(&self) -> &'static str {
        self.setting.key()
    }

    fn name(&self) -> &'static str {
        self.setting.name()
    }

    fn description(&self) -> &'static str {
        self.setting.description()
    }

    fn state(&self, scope: Scope, cx: &App) -> ControlState {
        self.setting.state(scope, cx)
    }

    fn step(&self, step: isize, target: EditTarget, cx: &mut App) {
        self.setting.step(step, target, cx)
    }

    fn step_clamped(&self, step: isize, target: EditTarget, cx: &mut App) {
        self.setting.step_clamped(step, target, cx)
    }

    fn choose(&self, index: usize, target: EditTarget, cx: &mut App) {
        self.setting.choose(index, target, cx)
    }

    fn pick_folder(&self, folder: PathBuf, scope: Scope, cx: &mut App) {
        self.setting.pick_folder(folder, scope, cx)
    }

    fn set_entries(&self, entries: Vec<String>, scope: Scope, cx: &mut App) {
        self.setting.set_entries(entries, scope, cx)
    }

    fn changed_from(&self, scope: Scope, cx: &App) -> Option<SharedString> {
        self.setting.changed_from(scope, cx)
    }

    fn note(&self, scope: Scope, cx: &App) -> Option<Note> {
        self.setting.note(scope, cx)
    }

    fn run_action(&self, index: usize, target: EditTarget, cx: &mut App) {
        self.setting.run_action(index, target, cx)
    }

    fn reset(&self, scope: Scope, cx: &mut App) {
        self.setting.reset(scope, cx)
    }

    fn check(&self, value: &toml::Value, scope: Scope, cx: &App) -> Result<(), String> {
        self.setting.check(value, scope, cx)
    }

    fn shown(&self, scope: Scope, cx: &App) -> bool {
        (self.when)(scope, cx) && self.setting.shown(scope, cx)
    }
}

impl<T: Clone + PartialEq + Serialize + DeserializeOwned + Sync> AnySetting for Setting<T> {
    fn key(&self) -> &'static str {
        self.key
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn description(&self) -> &'static str {
        self.description
    }

    fn state(&self, scope: Scope, cx: &App) -> ControlState {
        let value = self.get_in(scope, cx);
        let choices = self.choices(scope, cx);
        let selected = choices.iter().position(|choice| choice.holds(&value));
        match self.control {
            Control::Switch(_) => ControlState::Toggle(selected == Some(1)),
            Control::Segmented(_) => ControlState::Segmented {
                labels: choices.into_iter().map(|choice| choice.label).collect(),
                selected,
            },
            Control::Select(_) | Control::OpenSelect(_) => ControlState::Select {
                label: self.label(&value, scope, cx),
                sections: sections(&choices),
                options: choices.into_iter().map(|choice| choice.label).collect(),
                selected,
                actions: cx
                    .try_global::<Settings>()
                    .map(|settings| settings.actions(self.key))
                    .unwrap_or_default()
                    .iter()
                    .map(|action| (action.icon, (action.label)(scope, cx)))
                    .collect(),
            },
            Control::Stepper(_) => ControlState::Stepper {
                label: self.label(&value, scope, cx),
                can_decrease: selected.is_some_and(|index| index > 0),
                can_increase: selected.is_some_and(|index| index + 1 < choices.len()),
            },
            Control::Folder { .. } => ControlState::Folder {
                label: self.label(&value, scope, cx),
            },
            Control::List { paths, entries, .. } => ControlState::List {
                entries: entries(&value),
                paths,
            },
        }
    }

    fn step(&self, step: isize, target: EditTarget, cx: &mut App) {
        let wrap = !matches!(self.control, Control::Stepper(_));
        self.move_by(step, wrap, target, cx);
    }

    fn step_clamped(&self, step: isize, target: EditTarget, cx: &mut App) {
        self.move_by(step, false, target, cx);
    }

    fn choose(&self, index: usize, target: EditTarget, cx: &mut App) {
        let Some(choice) = self.choices(target.shown, cx).into_iter().nth(index) else {
            return;
        };
        let scope = choice.only_in.unwrap_or(target.edited);
        self.set_in(choice.value, scope, cx);
    }

    fn pick_folder(&self, folder: PathBuf, scope: Scope, cx: &mut App) {
        if let Control::Folder { pick, .. } = self.control {
            self.set_in(pick(folder), scope, cx);
        }
    }

    fn set_entries(&self, entries: Vec<String>, scope: Scope, cx: &mut App) {
        if let Control::List { set, .. } = self.control {
            self.set_in(set(entries), scope, cx);
        }
    }

    fn changed_from(&self, scope: Scope, cx: &App) -> Option<SharedString> {
        let underneath = self.underneath(scope, cx);
        let changed = match scope {
            Scope::Everywhere => self.get_in(scope, cx) != underneath,
            Scope::Project(_) => cx.global::<Settings>().own_value(scope, self.key).is_some(),
        };
        changed.then(|| self.label(&underneath, scope, cx))
    }

    fn note(&self, scope: Scope, cx: &App) -> Option<Note> {
        let value = self.get_in(scope, cx);
        self.choices(scope, cx)
            .into_iter()
            .find(|choice| choice.holds(&value))
            .and_then(|choice| choice.note)
    }

    fn run_action(&self, index: usize, target: EditTarget, cx: &mut App) {
        let run = cx
            .try_global::<Settings>()
            .and_then(|settings| settings.actions(self.key).get(index))
            .map(|action| action.run.clone());
        if let Some(run) = run {
            run(target, cx);
        }
    }

    fn reset(&self, scope: Scope, cx: &mut App) {
        self.set_in(self.underneath(scope, cx), scope, cx);
    }

    fn check(&self, value: &toml::Value, scope: Scope, cx: &App) -> Result<(), String> {
        let value: T = value
            .clone()
            .try_into()
            .map_err(|error: toml::de::Error| error.message().to_string())?;
        if matches!(
            self.control,
            Control::OpenSelect(_) | Control::Folder { .. } | Control::List { .. }
        ) {
            return Ok(());
        }
        let choices = self.choices(scope, cx);
        if choices.iter().any(|choice| choice.holds(&value)) {
            return Ok(());
        }
        let accepted: Vec<String> = choices
            .iter()
            .flat_map(Choice::values)
            .filter_map(|value| toml::Value::try_from(value).ok())
            .map(|value| value.to_string())
            .collect();
        Err(format!("expected one of {}", accepted.join(", ")))
    }
}

#[cfg(test)]
mod tests;
