//! The UI and code font families, and the font files bundled with the app.

use std::{borrow::Cow, cell::OnceCell};

use gpui::{App, Global, SharedString, font};
use refineable::Refineable;

#[derive(Refineable, Clone, Debug)]
#[refineable(Debug, serde::Deserialize)]
pub struct ThemeFonts {
    /// Interface text.
    pub ui: SharedString,
    /// Code and diffs.
    pub code: SharedString,
}

/// The bundled families for each role, the default first. Geist and Geist Mono ship too, so both
/// pairings can be compared in the running app.
pub(crate) const UI: [&str; 2] = ["Inter", "Geist"];
pub(crate) const CODE: [&str; 2] = ["JetBrains Mono", "Geist Mono"];

impl ThemeFonts {
    pub fn default_pair() -> Self {
        Self {
            ui: UI[0].into(),
            code: CODE[0].into(),
        }
    }
}

macro_rules! bundled {
    ($($path:literal),* $(,)?) => {
        [$(include_bytes!(concat!("../../../assets/fonts/", $path)).as_slice()),*]
    };
}

const BUNDLED: [&[u8]; 11] = bundled![
    "inter/Inter-Regular.ttf",
    "inter/Inter-Italic.ttf",
    "inter/Inter-Medium.ttf",
    "inter/Inter-SemiBold.ttf",
    "jetbrains-mono/JetBrainsMono-Regular.ttf",
    "jetbrains-mono/JetBrainsMono-Medium.ttf",
    "geist/Geist-Regular.ttf",
    "geist/Geist-Medium.ttf",
    "geist/Geist-SemiBold.ttf",
    "geist-mono/GeistMono-Regular.ttf",
    "geist-mono/GeistMono-Medium.ttf",
];

/// The font of the interface, for text GPUI doesn't draw.
pub const INTER: &[u8] = BUNDLED[0];

pub(crate) fn load_bundled(cx: &mut App) {
    cx.set_global(CanLookUp::default());
    cx.text_system()
        .add_fonts(BUNDLED.iter().map(|font| Cow::Borrowed(*font)).collect())
        .expect("the bundled fonts are valid");
}

/// The fonts GPUI draws with when it can't find the one it's asked for. It panics without them.
pub(crate) const GPUI_FALLBACKS: [&str; 8] = [
    "Helvetica",
    "Segoe UI",
    "Ubuntu",
    "Adwaita Sans",
    "Cantarell",
    "Noto Sans",
    "DejaVu Sans",
    "Arial",
];

/// Whether GPUI can look for a font that may be missing without a panic. Kept once it's known,
/// because listing the fonts takes macOS up to 30 ms.
#[derive(Default)]
struct CanLookUp(OnceCell<bool>);

impl Global for CanLookUp {}

/// Whether text that asks for `family` is drawn in it. Only a lookup can tell, because the list of
/// fonts leaves out names that work, such as `menlo` on macOS and a family's name in another
/// language.
pub(crate) fn is_installed(family: &SharedString, cx: &App) -> bool {
    if UI.iter().chain(&CODE).any(|bundled| family == bundled) {
        return true;
    }
    let fonts = cx.text_system();
    let can_look_up = cx.global::<CanLookUp>().0.get_or_init(|| {
        let names = fonts.all_font_names();
        names.iter().any(|name| GPUI_FALLBACKS.contains(&&**name))
    });
    if !can_look_up {
        return fonts.all_font_names().contains(&family.to_string());
    }
    let drawn = fonts.get_font_for_id(fonts.resolve_font(&font(family.clone())));
    drawn.is_some_and(|drawn| drawn.family.eq_ignore_ascii_case(family))
}
