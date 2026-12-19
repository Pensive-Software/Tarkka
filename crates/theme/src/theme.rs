//! A named set of colors and fonts, the themes Tarkka ships, and the user themes layered over
//! them.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::LazyLock,
};

use gpui::{Global, Hsla, SharedString};
use refineable::Refineable;
use settings::Scope;

use crate::{ThemeColors, ThemeFile, ThemeFonts};

/// A theme that ships with Tarkka, written as a theme file.
pub(crate) struct BuiltIn {
    /// The name `settings.toml` and `extends` use.
    pub(crate) key: &'static str,
    /// The name the app shows.
    pub(crate) name: &'static str,
    source: &'static str,
}

/// The themes the Theme setting lists. The first is the default, and the one a user theme
/// extends when it names none.
pub(crate) const BUILT_IN: [BuiltIn; 3] = [
    BuiltIn {
        key: "tarkka-dark",
        name: "Tarkka Dark",
        source: include_str!("../themes/tarkka-dark.toml"),
    },
    BuiltIn {
        key: "tarkka-light",
        name: "Tarkka Light",
        source: include_str!("../themes/tarkka-light.toml"),
    },
    BuiltIn {
        key: "tarkka-paper",
        name: "Tarkka Paper",
        source: include_str!("../themes/tarkka-paper.toml"),
    },
];

/// The roles every theme shares. Every `extends` chain ends here, and the Theme setting doesn't
/// list it.
static BLANK: BuiltIn = BuiltIn {
    key: "blank",
    name: "Blank",
    source: include_str!("../themes/blank.toml"),
};

impl BuiltIn {
    pub(crate) fn find(key: &str) -> Option<&'static Self> {
        BUILT_IN
            .iter()
            .chain([&BLANK])
            .find(|built_in| built_in.key == key)
    }

    fn file(&self) -> &'static ThemeFile {
        static FILES: LazyLock<BTreeMap<&str, ThemeFile>> = LazyLock::new(|| {
            BUILT_IN
                .iter()
                .chain([&BLANK])
                .map(|built_in| {
                    let (file, _) = ThemeFile::from_toml(built_in.source)
                        .expect("a built-in theme is valid TOML");
                    (built_in.key, file)
                })
                .collect()
        });
        &FILES[self.key]
    }

    pub(crate) fn theme(&self) -> Theme {
        Theme::named(self.key, &UserThemes::default()).0
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: SharedString,
    /// The named colors the roles were picked from.
    pub palette: BTreeMap<SharedString, Hsla>,
    pub colors: ThemeColors,
    pub fonts: ThemeFonts,
}

impl Global for Theme {}

/// The theme files each scope adds to the built-in themes: the user's everywhere, and the ones a
/// project's repository shares in that project.
#[derive(Debug, Default)]
pub struct UserThemes(HashMap<Scope, Folder>);

/// A folder of theme files, by the name settings use, and where it is when it's on disk.
#[derive(Debug, Default)]
pub(crate) struct Folder {
    pub(crate) themes: BTreeMap<SharedString, ThemeFile>,
    path: Option<PathBuf>,
    /// The name to show for the project sharing it. None for the user's own.
    pub(crate) project: Option<SharedString>,
}

/// What the names of a project's themes start with, so that no file of the user's shares one. It's
/// the same in every project, so a name still fits when the repository is cloned or moved.
pub(crate) const PROJECT_PREFIX: &str = "project/";

impl Global for UserThemes {}

impl Theme {
    pub fn tarkka_dark() -> Self {
        BUILT_IN[0].theme()
    }

    pub fn tarkka_light() -> Self {
        BUILT_IN[1].theme()
    }

    pub fn tarkka_paper() -> Self {
        BUILT_IN[2].theme()
    }

    /// The theme called `name` as everywhere sees it, as [`Self::named_in`] builds it.
    pub fn named(name: &str, themes: &UserThemes) -> (Self, Vec<String>) {
        Self::named_in(Scope::Everywhere, name, themes)
    }

    /// The theme called `name` as `scope` sees it: every theme on its `extends` chain, from the end
    /// of the chain to `name`, each setting its palette, roles and fonts over the last. Roles then
    /// look up the palette the whole chain built, so changing a palette entry recolors every role
    /// that names it, whichever theme set the role. Returns what went wrong, such as a missing
    /// theme, a loop of themes extending each other, or roles nothing on the chain sets, which come
    /// from Tarkka Dark.
    pub(crate) fn named_in(scope: Scope, name: &str, themes: &UserThemes) -> (Self, Vec<String>) {
        let mut problems = Vec::new();
        let (shown_name, file) = layered(scope, name, themes, &mut problems);
        let mut roles = file.resolve(&mut problems);
        let colors = match toml::Value::Table(roles.clone()).try_into() {
            Ok(colors) => colors,
            Err(_) => {
                let (_, default) = layered(scope, BUILT_IN[0].key, themes, &mut Vec::new());
                let missing =
                    fill_missing(&mut roles, &default.resolve(&mut Vec::new()), "colors.");
                problems.push(format!(
                    "Theme `{name}` doesn't set {}, so they come from Tarkka Dark",
                    missing.join(", ")
                ));
                toml::Value::Table(roles)
                    .try_into()
                    .expect("Tarkka Dark sets every role")
            }
        };
        let mut fonts = ThemeFonts::default_pair();
        fonts.refine(&file.fonts);
        let theme = Self {
            name: shown_name,
            palette: file.palette,
            colors,
            fonts,
        };
        (theme, problems)
    }
}

/// Every file on `name`'s `extends` chain layered into one, and the name the app shows for it. A
/// missing theme or a loop stops the chain there, over Tarkka Dark.
fn layered(
    scope: Scope,
    name: &str,
    themes: &UserThemes,
    problems: &mut Vec<String>,
) -> (SharedString, ThemeFile) {
    let mut chain: Vec<(SharedString, &ThemeFile)> = Vec::new();
    let mut next = Some(SharedString::from(name.to_string()));
    while let Some(key) = next.take() {
        let default = (key != BUILT_IN[0].key).then(|| BUILT_IN[0].key.into());
        if chain.iter().any(|(seen, _)| *seen == key) {
            problems.push(format!("Theme `{key}` extends itself through other themes"));
            next = default;
            continue;
        }
        let file = match (BuiltIn::find(&key), themes.find(scope, &key)) {
            (Some(built_in), _) => built_in.file(),
            (None, Some(file)) => file,
            (None, None) => {
                problems.push(format!("There's no theme named `{key}`"));
                next = default;
                continue;
            }
        };
        next = match &file.extends {
            Some(parent) => Some(parent.clone()),
            None if key == BLANK.key => None,
            None => default,
        };
        chain.push((key, file));
    }
    let shown_name = chain.first().map_or(BUILT_IN[0].name.into(), |(key, _)| {
        BuiltIn::find(key).map_or(key.clone(), |built_in| built_in.name.into())
    });
    let mut file = ThemeFile::default();
    for (_, layer) in chain.iter().rev() {
        file.layer(layer);
    }
    (shown_name, file)
}

/// Copies each role `from` has and `roles` doesn't into `roles`, and returns their names.
/// `prefix` is the table `roles` came from, for reporting.
fn fill_missing(roles: &mut toml::Table, from: &toml::Table, prefix: &str) -> Vec<String> {
    let mut missing = Vec::new();
    for (key, value) in from {
        match (roles.get_mut(key), value) {
            (Some(toml::Value::Table(inner)), toml::Value::Table(from)) => {
                missing.extend(fill_missing(inner, from, &format!("{key}.")));
            }
            (Some(_), _) => {}
            (None, _) => {
                missing.push(format!("`{prefix}{key}`"));
                roles.insert(key.clone(), value.clone());
            }
        }
    }
    missing
}

impl UserThemes {
    /// Replaces the user's themes with the files given, as each file's name without `.toml` and
    /// its text, found in `folder` when they're on disk. A file that isn't valid TOML keeps its
    /// last good version. Returns what's wrong with the files, each problem naming its file.
    pub fn load(
        &mut self,
        files: impl IntoIterator<Item = (String, String)>,
        folder: Option<PathBuf>,
    ) -> Vec<String> {
        self.0
            .entry(Scope::Everywhere)
            .or_default()
            .load("", files, folder)
    }

    /// Like [`Self::load`], for the themes `project` shares. `name` is what to call the project.
    pub fn load_project(
        &mut self,
        project: usize,
        name: SharedString,
        files: impl IntoIterator<Item = (String, String)>,
        folder: PathBuf,
    ) -> Vec<String> {
        let shared = self.0.entry(Scope::Project(project)).or_default();
        shared.project = Some(name);
        shared.load(PROJECT_PREFIX, files, Some(folder))
    }

    /// The scopes whose themes have been read.
    pub(crate) fn scopes(&self) -> impl Iterator<Item = Scope> {
        self.0.keys().copied()
    }

    /// The folders `scope` can use: the user's, then its project's.
    pub(crate) fn folders(&self, scope: Scope) -> impl Iterator<Item = &Folder> {
        let project = (scope != Scope::Everywhere).then_some(scope);
        [Some(Scope::Everywhere), project]
            .into_iter()
            .flatten()
            .filter_map(|scope| self.0.get(&scope))
    }

    /// The theme called `name` as `scope` sees it.
    fn find(&self, scope: Scope, name: &str) -> Option<&ThemeFile> {
        self.folders(scope)
            .find_map(|folder| folder.themes.get(name))
    }
}

/// A theme's name without the prefix a project's has.
pub(crate) fn short_name(name: &str) -> &str {
    name.strip_prefix(PROJECT_PREFIX).unwrap_or(name)
}

impl Folder {
    /// Where its theme called `name` is, when it's on disk.
    pub(crate) fn path(&self, name: &str) -> Option<PathBuf> {
        Some(
            self.path
                .as_ref()?
                .join(format!("{}.toml", short_name(name))),
        )
    }

    fn load(
        &mut self,
        prefix: &str,
        files: impl IntoIterator<Item = (String, String)>,
        path: Option<PathBuf>,
    ) -> Vec<String> {
        let mut themes = BTreeMap::new();
        let mut problems = Vec::new();
        for (file, source) in files {
            let name = format!("{prefix}{file}");
            if BuiltIn::find(&name).is_some() {
                problems.push(format!(
                    "{file}.toml is skipped because `{file}` is a built-in theme's name"
                ));
                continue;
            }
            match ThemeFile::from_toml(&source) {
                Ok((theme, theme_problems)) => {
                    problems.extend(
                        theme_problems
                            .into_iter()
                            .map(|problem| format!("{file}.toml: {problem}")),
                    );
                    themes.insert(name.into(), theme);
                }
                Err(error) => {
                    problems.push(format!("{file}.toml: {error}"));
                    if let Some(last_good) = self.themes.remove(name.as_str()) {
                        themes.insert(name.into(), last_good);
                    }
                }
            }
        }
        self.themes = themes;
        self.path = path;
        problems
    }
}

#[cfg(test)]
#[expect(
    clippy::disallowed_methods,
    reason = "tests compare roles against the hex colors theme files hold"
)]
mod tests;
