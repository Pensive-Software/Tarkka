//! The title bar's menus: opens the palette as one, and says which part of the bar it's under.

use components::TitleBarCrumb;
use gpui::{App, Context, Window};

use super::Tarkka;
use crate::palette::TitleMenu;

impl Tarkka {
    /// Opens the palette as `menu`, under the part of the title bar that was clicked.
    pub(super) fn open_menu(
        &mut self,
        menu: TitleMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette(None, window, cx);
        if !self.palette_open() {
            return;
        }
        self.palette
            .update(cx, |palette, cx| palette.open_menu(menu, cx));
    }

    /// The part of the title bar the palette is open under, while it's open as a menu.
    pub(super) fn open_title_menu(&self, cx: &App) -> Option<TitleBarCrumb> {
        let menu = self.palette.read(cx).menu();
        Some(match menu.filter(|_| self.palette_open())? {
            TitleMenu::Project => TitleBarCrumb::Project,
            TitleMenu::Branch => TitleBarCrumb::Branch,
            TitleMenu::Worktrees => TitleBarCrumb::Worktrees,
        })
    }
}
