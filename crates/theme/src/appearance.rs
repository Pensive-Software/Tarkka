//! The appearance settings, and installing the theme, density and zoom they choose.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    path::PathBuf,
};

use gpui::{App, Global, Pixels, SharedString, Window};
use settings::{AnySetting, Category, Choice, Control, Page, Scope, Setting, Settings};
use strum::VariantArray;

use crate::{
    ActiveTheme, BUILT_IN, Density, DensityPreset, Theme, UserThemes,
    colors::MINIMUM_CONTRAST,
    dp,
    theme::{BuiltIn, Folder, PROJECT_PREFIX, short_name},
};

pub static APPEARANCE: Category = Category::new("Appearance", "Theme, size and fonts");

pub static THEME: Setting<SharedString> = Setting {
    key: "theme",
    name: "Theme",
    description: "The colors, and the fonts unless they're set below",
    default: SharedString::new_static(BUILT_IN[0].key),
    control: Control::Select(|scope, cx| {
        themes(scope, cx)
            .into_iter()
            .map(|theme| {
                let choice = theme.choice(theme.key.clone(), scope);
                let Some(folder) = theme.folder else {
                    return choice;
                };
                let (section, saved) = match &folder.project {
                    None => ("Your themes".to_string(), "Saved in".to_string()),
                    Some(name) => (format!("From {name}"), format!("From {name}, in")),
                };
                let choice = choice.section(section);
                match folder.path(&theme.key) {
                    Some(path) => choice.file_note(saved, path),
                    None => choice.note(format!("{saved} themes/{}.toml", theme.name)),
                }
            })
            .collect()
    }),
};

pub(crate) static CODE_COLORS: Setting<Option<SharedString>> = Setting {
    key: "code_colors",
    name: "Code colors",
    description: "Syntax colors from another theme. Follows Theme until it's set",
    default: None,
    control: Control::Select(code_colors),
};

/// A new theme that extends another, to save as a file.
pub struct ThemeCopy {
    /// The name settings use.
    pub key: SharedString,
    /// The file's name, without `.toml`.
    pub file: String,
    pub text: String,
    /// The project whose repository shares the theme it extends. The copy belongs there with it,
    /// since only that project can use either.
    pub project: Option<usize>,
}

/// A copy of the theme `scope` uses, under a name no theme has yet.
pub fn copy_of_theme(scope: Scope, cx: &App) -> ThemeCopy {
    let key = THEME.get_in(scope, cx);
    let listed = themes(scope, cx);
    let shared = listed
        .iter()
        .any(|theme| theme.key == key && theme.is_shared());
    let (prefix, project) = match scope {
        Scope::Project(project) if shared => (PROJECT_PREFIX, Some(project)),
        _ => ("", None),
    };
    let base = short_name(&key);
    let taken =
        |key: &str| listed.iter().any(|theme| theme.key == key) || BuiltIn::find(key).is_some();
    let file = (1..)
        .map(|count| match count {
            1 => format!("{base}-copy"),
            count => format!("{base}-copy-{count}"),
        })
        .find(|file| !taken(&format!("{prefix}{file}")))
        .expect("some count is free");
    let text = format!(
        "# A copy of {}. Set palette entries, roles and fonts here to change it.\nextends = \"{key}\"\n",
        theme_name(scope, cx)
    );
    ThemeCopy {
        key: format!("{prefix}{file}").into(),
        file,
        text,
        project,
    }
}

/// The name of the theme `scope` uses.
pub fn theme_name(scope: Scope, cx: &App) -> SharedString {
    let key = THEME.get_in(scope, cx);
    themes(scope, cx)
        .into_iter()
        .find(|theme| theme.key == key)
        .map_or(key, |theme| theme.name)
}

/// Uses the theme called `key`.
pub fn use_theme(key: &str, cx: &mut App) {
    THEME.set(key.to_string().into(), cx);
}

/// A theme the settings can pick: the name they use, the name the app shows, and the folder it's
/// in unless it's built in.
struct Listed<'a> {
    key: SharedString,
    name: SharedString,
    folder: Option<&'a Folder>,
}

impl Listed<'_> {
    /// Whether a project's repository shares it.
    fn is_shared(&self) -> bool {
        self.folder.is_some_and(|folder| folder.project.is_some())
    }

    /// The choice of it in `scope`, the one it was listed for.
    fn choice<T>(&self, value: T, scope: Scope) -> Choice<T> {
        let choice = Choice::new(value, self.name.clone());
        match self.is_shared() {
            true => choice.only_in(scope),
            false => choice,
        }
    }
}

/// Every theme `scope` can use: the built-in ones, the user's, then the ones its project shares.
fn themes(scope: Scope, cx: &App) -> Vec<Listed<'_>> {
    let built_in = BUILT_IN.iter().map(|built_in| Listed {
        key: built_in.key.into(),
        name: built_in.name.into(),
        folder: None,
    });
    let folders = cx.try_global::<UserThemes>().into_iter();
    let files = folders.flat_map(|themes| themes.folders(scope));
    let files = files.flat_map(|folder| {
        folder.themes.keys().map(move |key| Listed {
            key: key.clone(),
            name: short_name(key).to_string().into(),
            folder: Some(folder),
        })
    });
    built_in.chain(files).collect()
}

/// The themes whose code colors read well on the theme `scope` uses, then the others, each under
/// what it was made for and with a warning.
fn code_colors(scope: Scope, cx: &App) -> Vec<Choice<Option<SharedString>>> {
    let no_user_themes = UserThemes::default();
    let user_themes = cx.try_global::<UserThemes>().unwrap_or(&no_user_themes);
    let colors = &Theme::named_in(scope, &THEME.get_in(scope, cx), user_themes)
        .0
        .colors;
    let mut choices: Vec<_> = themes(scope, cx)
        .into_iter()
        .map(|theme| {
            let code = Theme::named_in(scope, &theme.key, user_themes).0.colors;
            let choice = theme.choice(Some(theme.key.clone()), scope);
            if code.syntax.reads_on(colors) {
                return (None, choice);
            }
            let (section, warning) = if code.is_light() == colors.is_light() {
                (
                    "Low contrast on this theme".to_string(),
                    "Contrast might be harmed on this theme".to_string(),
                )
            } else {
                let made_for = if code.is_light() { "light" } else { "dark" };
                (
                    format!("Made for {made_for} themes"),
                    format!("Made for {made_for} themes, so contrast might be harmed"),
                )
            };
            let choice = choice.section(section.clone()).warning(warning);
            (Some(section), choice)
        })
        .collect();
    choices.sort_by(|(a, _), (b, _)| a.cmp(b));
    [Choice::new(None, "From the theme")]
        .into_iter()
        .chain(choices.into_iter().map(|(_, choice)| choice))
        .collect()
}

pub(crate) static DENSITY: Setting<DensityPreset> = Setting {
    key: "density",
    name: "Density",
    description: "Calm has larger text and 30 px rows",
    default: DensityPreset::Calm,
    control: Control::Segmented(|_, _| {
        DensityPreset::VARIANTS
            .iter()
            .map(|preset| Choice::new(*preset, <&str>::from(preset)))
            .collect()
    }),
};

const ZOOM_LEVELS: [u32; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

pub(crate) static ZOOM: Setting<u32> = Setting {
    key: "zoom",
    name: "Zoom",
    description: "Everything in the window",
    default: 100,
    control: Control::Stepper(|_, _| {
        ZOOM_LEVELS
            .iter()
            .map(|zoom| Choice::new(*zoom, format!("{zoom}%")))
            .collect()
    }),
};

/// Unset follows Density, so it's the choice at Density's size, and a file can still name that
/// size.
pub(crate) static CODE_SIZE: Setting<Option<u32>> = Setting {
    key: "code_size",
    name: "Code size",
    description: "Code and diffs at 100% zoom. Follows Density until it's set",
    default: None,
    control: Control::Stepper(|scope, cx| {
        let from_density = DENSITY.get_in(scope, cx).density().code.size.0 as u32;
        (10..=24)
            .map(|size| {
                let label = format!("{size} px");
                if size == from_density {
                    Choice::new(None, label).also(Some(size))
                } else {
                    Choice::new(Some(size), label)
                }
            })
            .collect()
    }),
};

pub(crate) static UI_FONT: Setting<Option<SharedString>> = Setting {
    key: "fonts.ui",
    name: "Interface font",
    description: "Menus, labels and body text",
    default: None,
    control: Control::Select(|_, _| fonts(["Inter", "Geist"])),
};

pub(crate) static CODE_FONT: Setting<Option<SharedString>> = Setting {
    key: "fonts.code",
    name: "Code font",
    description: "Code and diffs",
    default: None,
    control: Control::Select(|_, _| fonts(["JetBrains Mono", "Geist Mono"])),
};

/// The theme's font, then the bundled ones. Any installed font works when written in the file.
fn fonts(bundled: [&'static str; 2]) -> Vec<Choice<Option<SharedString>>> {
    [Choice::new(None, "From the theme")]
        .into_iter()
        .chain(bundled.map(|font| Choice::new(Some(font.into()), font)))
        .collect()
}

pub(crate) fn declare(cx: &mut App) {
    let page = |name| Page::new(&APPEARANCE, name);
    let theme: [&'static dyn AnySetting; 2] = [&THEME, &CODE_COLORS];
    Settings::declare(page("Theme"), theme, cx);
    let size: [&'static dyn AnySetting; 3] = [&DENSITY, &ZOOM, &CODE_SIZE];
    Settings::declare(page("Size"), size, cx);
    let fonts: [&'static dyn AnySetting; 2] = [&UI_FONT, &CODE_FONT];
    Settings::declare(page("Fonts"), fonts, cx);
}

/// The theme and density each scope's settings ask for, built once until the settings or themes
/// change.
#[derive(Default)]
struct Appearances {
    built: HashMap<Scope, (Theme, Density)>,
    /// The scope whose theme and density are the globals now.
    installed: Option<Scope>,
}

impl Global for Appearances {}

/// Builds the theme and density the settings ask for again, after they or the themes change, and
/// installs them again for the scope they were installed for. Returns what went wrong building the
/// theme, there, in each scope a window shows and in each scope whose themes have been read.
pub fn apply(cx: &mut App) -> Vec<String> {
    let installed = cx
        .try_global::<Appearances>()
        .and_then(|appearances| appearances.installed)
        .unwrap_or_default();
    let read = cx.try_global::<UserThemes>().into_iter();
    let scopes: BTreeSet<_> = read
        .flat_map(UserThemes::scopes)
        .chain(Scope::shown(cx))
        .chain([installed])
        .collect();
    let mut problems = BTreeSet::new();
    let mut built = HashMap::new();
    for scope in scopes {
        let (theme, density, scope_problems) = build(scope, cx);
        problems.extend(scope_problems);
        built.insert(scope, (theme, density));
    }
    cx.set_global(Appearances {
        built,
        installed: None,
    });
    install(installed, cx);
    problems.into_iter().collect()
}

/// A theme file in use with text below the contrast minimum.
#[derive(Debug)]
pub struct LowContrast {
    /// Where the file is, or only its name when it isn't on disk.
    pub file: PathBuf,
    /// Each role below the minimum, as the file names it, and its contrast, from the lowest up.
    roles: Vec<(String, f32)>,
}

/// Which file, and its worst roles.
impl fmt::Display for LowContrast {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        const NAMED: usize = 3;
        let file = self.file.file_name().unwrap_or_default().display();
        write!(f, "{file} has text under {MINIMUM_CONTRAST}:1")?;
        for (index, (role, contrast)) in self.roles.iter().take(NAMED).enumerate() {
            let before = if index == 0 { ":" } else { "," };
            // Rounded down, so one just under the minimum doesn't read as meeting it.
            let contrast = (contrast * 100.).floor() / 100.;
            write!(f, "{before} `{role}` at {contrast}:1")?;
        }
        match self.roles.len().saturating_sub(NAMED) {
            0 => Ok(()),
            more => write!(f, " and {more} more"),
        }
    }
}

/// The theme files among those `apply` built last that have text below the contrast minimum. Code
/// colors picked from another theme aren't the file's own, and their setting has its own warning.
pub fn low_contrast(cx: &App) -> Vec<LowContrast> {
    let (Some(appearances), Some(user_themes)) = (
        cx.try_global::<Appearances>(),
        cx.try_global::<UserThemes>(),
    ) else {
        return Vec::new();
    };
    let mut files = BTreeMap::new();
    for (scope, (theme, _)) in &appearances.built {
        let mut folders = user_themes.folders(*scope);
        let Some(folder) = folders.find(|folder| folder.themes.contains_key(&theme.name)) else {
            continue;
        };
        let colors = &theme.colors;
        let mut roles = colors.text_roles();
        if CODE_COLORS.get_in(*scope, cx).is_none() {
            roles.extend(colors.syntax.roles());
        }
        let low = colors.low_contrast(roles).into_iter();
        let low: Vec<_> = low.map(|(role, contrast)| (role.key(), contrast)).collect();
        if !low.is_empty() {
            let file = (folder.path(&theme.name))
                .unwrap_or_else(|| format!("{}.toml", short_name(&theme.name)).into());
            files.insert(file, low);
        }
    }
    (files.into_iter())
        .map(|(file, roles)| LowContrast { file, roles })
        .collect()
}

/// Installs the theme and density for `scope`. A window installs its project's as it draws, so
/// each window looks the way its project's settings ask. It does nothing until `apply` has run, so
/// a mock that installs a theme itself keeps it.
pub fn install(scope: Scope, cx: &mut App) {
    let Some(appearances) = cx.try_global::<Appearances>() else {
        return;
    };
    if appearances.installed == Some(scope) {
        return;
    }
    let (theme, density) = match appearances.built.get(&scope) {
        Some(built) => built.clone(),
        None => {
            let (theme, density, _) = build(scope, cx);
            (theme, density)
        }
    };
    let appearances = cx.global_mut::<Appearances>();
    appearances
        .built
        .insert(scope, (theme.clone(), density.clone()));
    appearances.installed = Some(scope);
    cx.set_global(theme);
    cx.set_global(density);
}

/// The theme and density a window draws with, for code that runs between its draws, such as an
/// event handler, when another window may have drawn since.
pub trait WindowTheme {
    fn theme<'a>(&self, cx: &'a App) -> &'a Theme;
    fn density<'a>(&self, cx: &'a App) -> &'a Density;
}

impl WindowTheme for Window {
    fn theme<'a>(&self, cx: &'a App) -> &'a Theme {
        built_for(self, cx).map_or_else(|| cx.theme(), |(theme, _)| theme)
    }

    fn density<'a>(&self, cx: &'a App) -> &'a Density {
        built_for(self, cx).map_or_else(|| cx.density(), |(_, density)| density)
    }
}

/// What `window`'s project's settings built, unless the window drew last. Then what's installed is
/// its own, and may be a mock's.
fn built_for<'a>(window: &Window, cx: &'a App) -> Option<&'a (Theme, Density)> {
    let scope = Scope::of(window, cx);
    let appearances = cx.try_global::<Appearances>()?;
    (appearances.installed != Some(scope))
        .then(|| appearances.built.get(&scope))
        .flatten()
}

/// The theme and density the settings ask for in `scope`, and what went wrong building the theme.
/// A project whose settings hold its own themes draws with everywhere's until they're read, so it
/// doesn't flash Tarkka Dark or report them missing.
fn build(scope: Scope, cx: &App) -> (Theme, Density, Vec<String>) {
    let no_user_themes = UserThemes::default();
    let user_themes = cx.try_global::<UserThemes>().unwrap_or(&no_user_themes);
    let themes = [Some(THEME.get_in(scope, cx)), CODE_COLORS.get_in(scope, cx)];
    let mut held = themes.iter().flatten();
    let unread = held.any(|key| key.starts_with(PROJECT_PREFIX))
        && !user_themes.scopes().any(|read| read == scope);
    let from = if unread { Scope::Everywhere } else { scope };
    let (mut theme, mut problems) = Theme::named_in(scope, &THEME.get_in(from, cx), user_themes);
    if let Some(code_colors) = CODE_COLORS.get_in(from, cx) {
        let (code, code_problems) = Theme::named_in(scope, &code_colors, user_themes);
        theme.colors.syntax = code.colors.syntax;
        problems.extend(code_problems);
    }
    if let Some(font) = UI_FONT.get_in(scope, cx) {
        theme.fonts.ui = font;
    }
    if let Some(font) = CODE_FONT.get_in(scope, cx) {
        theme.fonts.code = font;
    }
    let mut density = DENSITY.get_in(scope, cx).density();
    if let Some(size) = CODE_SIZE.get_in(scope, cx) {
        let size = size as f32;
        density.code.size = dp(size);
        density.code.line_height = dp((size * 1.5).round());
        density.terminal.size = dp(size);
        density.terminal.line_height = dp((size * 1.3).round());
    }
    (theme, density, problems)
}

/// The window's rem size at the zoom the settings ask for. Everything sized in `Dp` follows it.
pub fn rem_size(window: &Window, cx: &App) -> Pixels {
    crate::dp::zoomed_rem(ZOOM.get(window, cx) as f32 / 100.)
}

/// Sets the density and zoom, as Settings would.
pub fn set_size(density: DensityPreset, zoom: u32, cx: &mut App) {
    DENSITY.set(density, cx);
    ZOOM.set(zoom, cx);
    apply(cx);
}

/// Moves the zoom `step` levels, stopping at the smallest and largest.
pub fn step_zoom(step: isize, cx: &mut App) {
    ZOOM.step(step, Scope::Everywhere, cx);
    cx.refresh_windows();
}

pub fn reset_zoom(cx: &mut App) {
    ZOOM.reset(cx);
    cx.refresh_windows();
}

#[cfg(test)]
mod tests;
