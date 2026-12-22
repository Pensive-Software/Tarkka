//! Finding the pull request to look at: a panel of filters beside the rail, and the page that
//! lists what the picked one matches.

mod columns;
mod filter;
mod filter_bar;
mod finder;
mod for_you;
mod header;
mod hover;
mod look;
#[cfg(feature = "mocks")]
mod mocks;
mod page;
mod panel;
mod row;
mod stack;

use gpui::{App, AppContext, Entity};
use model::Projects;

#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

use self::panel::FiltersPanel;
pub(crate) use self::{filter_bar::bind_keys, finder::Finder, page::Page};

/// The two views that show what `finder` finds: the panel beside the rail, then the page.
pub(crate) fn views(
    finder: Entity<Finder>,
    projects: Entity<Projects>,
    cx: &mut App,
) -> (Entity<FiltersPanel>, Entity<Page>) {
    let panel = cx.new(|cx| FiltersPanel::new(finder.clone(), cx));
    let page = cx.new(|cx| Page::new(finder, projects, cx));
    (panel, page)
}
