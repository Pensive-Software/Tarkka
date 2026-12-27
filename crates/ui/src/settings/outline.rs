//! What the settings view lists: each category with its icon and description, then its pages of
//! declared settings, in the order the rail shows them.

use components::IconName;
use gpui::App;
use model::{PACKAGE_FILE, ProjectId, RunKind};
use settings::{AnySetting, Scope, Scopes, Settings};

use crate::{editor, languages, notices, palette, project, run_configs, terminal, updates};

/// The categories Tarkka knows, in the rail's order, with their icons. A setting can name a
/// category that isn't here, and it's listed last with the gear for its icon.
static KNOWN: [(&settings::Category, IconName); 10] = [
    (&theme::APPEARANCE, IconName::Palette),
    (&palette::CATEGORY, IconName::Command),
    (&editor::CATEGORY, IconName::FileText),
    (&languages::CATEGORY, IconName::Braces),
    (&project::files_options::CATEGORY, IconName::Files),
    (&crate::GIT, IconName::GitBranch),
    (&run_configs::CATEGORY, IconName::Play),
    (&notices::CATEGORY, IconName::Bell),
    (&terminal::options::CATEGORY, IconName::SquareTerminal),
    (&updates::CATEGORY, IconName::ArrowDownToLine),
];

pub(crate) struct Category {
    pub name: &'static str,
    pub icon: IconName,
    pub description: &'static str,
    /// Whose settings its rows show and change.
    pub scope: Scope,
    /// Whether it shows `scope` whichever way the settings view is switched.
    pub fixed: bool,
    pub pages: Vec<Page>,
}

pub(crate) struct Page {
    pub name: &'static str,
    /// The kind of run configurations the page lists after its settings.
    pub run_configs: Option<RunKind>,
    /// Those of the first card, then each labeled card's.
    pub settings: Vec<&'static dyn AnySetting>,
    /// Where each card after the first starts in `settings`, with its label.
    pub cards: Vec<(usize, &'static str)>,
}

impl Page {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            run_configs: None,
            settings: Vec::new(),
            cards: Vec::new(),
        }
    }

    pub fn position(&self, key: &str) -> Option<usize> {
        self.settings
            .iter()
            .position(|setting| setting.key() == key)
    }

    pub fn lists(&self, key: &str) -> bool {
        self.position(key).is_some()
    }

    /// Each card's label, if it has one, and its range of `settings`. The first card has no
    /// label, and is left out when it has no settings.
    pub fn card_ranges(&self) -> Vec<(Option<&'static str>, std::ops::Range<usize>)> {
        let starts: Vec<_> = std::iter::once((0, None))
            .chain(
                self.cards
                    .iter()
                    .map(|(start, label)| (*start, Some(*label))),
            )
            .collect();
        starts
            .iter()
            .enumerate()
            .map(|(index, (start, label))| {
                let end = starts
                    .get(index + 1)
                    .map_or(self.settings.len(), |(next, _)| *next);
                (*label, *start..end)
            })
            .filter(|(label, range)| label.is_some() || !range.is_empty())
            .collect()
    }
}

/// Pages that list run configurations, under any settings they have, by category and name. They're
/// their category's last, in this order.
static RUN_PAGES: [(&settings::Category, &str, RunKind); 3] = [
    (&run_configs::CATEGORY, "Project", RunKind::Project),
    (&run_configs::CATEGORY, "Local", RunKind::Local),
    (&run_configs::CATEGORY, PACKAGE_FILE, RunKind::Script),
];

/// A page by its category's name and its own.
type Listing = (&'static str, &'static str);

/// A setting with the label of the card it's listed in, or `None` for the page's first card.
type Carded = (Option<&'static str>, &'static dyn AnySetting);

/// Fills `page` with `settings`: those of the first card first, then each labeled card's, in the
/// order its label first appears.
fn lay_out_cards(page: &mut Page, mut settings: Vec<Carded>) {
    let mut labels: Vec<&'static str> = Vec::new();
    for (label, _) in &settings {
        if let Some(label) = label
            && !labels.contains(label)
        {
            labels.push(label);
        }
    }
    settings.sort_by_key(|(label, _)| {
        label.map_or(0, |label| {
            1 + labels.iter().position(|known| *known == label).unwrap_or(0)
        })
    });
    for (index, (label, setting)) in settings.into_iter().enumerate() {
        if let Some(label) = label
            && page.cards.last().is_none_or(|(_, last)| *last != label)
        {
            page.cards.push((index, label));
        }
        page.settings.push(setting);
    }
}

/// Every declared setting that can be set and is shown in the scope its category shows, by
/// category and page, with the settings view switched to `chosen` in a window showing `project`.
pub(crate) fn outline(chosen: Scope, project: Option<ProjectId>, cx: &App) -> Vec<Category> {
    let mut categories: Vec<Category> = Vec::new();
    let mut listed: Vec<(Listing, Vec<Carded>)> = Vec::new();
    let declared = cx
        .try_global::<Settings>()
        .into_iter()
        .flat_map(|settings| {
            settings.declared().filter_map(move |(page, setting)| {
                let scope = page.category.shown_in(chosen, project)?;
                (settings.applies(setting, scope) && setting.shown(scope, cx))
                    .then_some((page, setting, scope))
            })
        });
    for (page, setting, scope) in declared {
        let declared = page.category;
        let category = listed_category(&mut categories, declared, scope);
        let listing = (declared.name(), page.name);
        if !category.pages.iter().any(|known| known.name == page.name) {
            category.pages.push(Page::new(page.name));
        }
        let card = (page.card, setting);
        match listed.iter_mut().find(|(known, _)| *known == listing) {
            Some((_, settings)) => settings.push(card),
            None => listed.push((listing, vec![card])),
        }
    }
    for (declared, name, kind) in &RUN_PAGES {
        if let Some(scope) = declared.shown_in(chosen, project) {
            let pages = &mut listed_category(&mut categories, declared, scope).pages;
            let page = match pages.iter().position(|page| page.name == *name) {
                Some(index) => pages.remove(index),
                // Its setting is only listed for a project with a package.json.
                None if *kind == RunKind::Script => continue,
                None => Page::new(name),
            };
            pages.push(Page {
                run_configs: Some(*kind),
                ..page
            });
        }
    }
    for category in &mut categories {
        for page in &mut category.pages {
            let settings = listed
                .iter_mut()
                .find(|(listing, _)| *listing == (category.name, page.name))
                .map(|(_, settings)| std::mem::take(settings))
                .unwrap_or_default();
            lay_out_cards(page, settings);
        }
    }
    categories.sort_by_key(|category| {
        KNOWN
            .iter()
            .position(|(known, _)| known.name() == category.name)
            .unwrap_or(KNOWN.len())
    });
    categories
}

/// `declared` as `categories` lists it, showing `scope`, added at the end when it isn't yet.
fn listed_category<'a>(
    categories: &'a mut Vec<Category>,
    declared: &'static settings::Category,
    scope: Scope,
) -> &'a mut Category {
    let index = match categories
        .iter()
        .position(|category| category.name == declared.name())
    {
        Some(index) => index,
        None => {
            let icon = KNOWN
                .iter()
                .find(|(known, _)| *known == declared)
                .map_or(IconName::Settings, |(_, icon)| *icon);
            categories.push(Category {
                name: declared.name(),
                icon,
                description: declared.description(),
                scope,
                fixed: declared.scopes() != Scopes::Both,
                pages: Vec::new(),
            });
            categories.len() - 1
        }
    };
    &mut categories[index]
}
