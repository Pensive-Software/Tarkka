//! The settings page beside the sidebar: every category's settings in one scroll, or a search's
//! matches.

use components::{
    Card, CardLabel, CategoryHeading, Icon, IconName, NavItem, NavList, PageHeading, SettingRow,
};
use gpui::{AnyElement, App, Context, SharedString, div, prelude::*};
use model::Desktop;
use settings::{AnySetting, Note, Scope};
use theme::{ActiveTheme, HAIRLINE, IconSize, Typeset, dp};

use super::{
    Anchor, SettingsView, Spot,
    lists::Lists,
    outline::Category,
    search::{Hit, Hits},
};
use crate::{
    setting_control::{SettingMenus, setting_control},
    view_callback_with,
};

impl SettingsView {
    pub(super) fn results_list(
        &self,
        outline: &[Category],
        hits: &Hits,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = |hit: &Hit| outline[hit.category].pages[hit.page].name;
        let here = self.results(&hits.here, |hit| page(hit).into(), cx);
        let elsewhere = self.results(
            &hits.elsewhere,
            |hit| format!("{} › {}", outline[hit.category].name, page(hit)).into(),
            cx,
        );
        let colors = &cx.theme().colors;
        let density = cx.density();
        let label = |text: SharedString, icon: Option<IconName>| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .pt_2p5()
                .pb_1()
                .px(dp(18.))
                .typeset(density.label)
                .text_color(colors.text_faint)
                .children(icon.map(|icon| {
                    Icon::new(icon)
                        .size(IconSize::Medium)
                        .color(colors.text_faint)
                }))
                .child(text.to_uppercase())
        };
        let home = &outline[self.home()];
        let both = !hits.here.is_empty() && !hits.elsewhere.is_empty();
        div()
            .flex()
            .flex_col()
            .when_some(here, |list, here| {
                list.child(label(format!("In {}", home.name).into(), Some(home.icon)))
                    .child(here)
            })
            .when(both, |list| {
                list.child(div().h(HAIRLINE).mx_4().mt_2p5().bg(colors.border_subtle))
            })
            .when_some(elsewhere, |list, elsewhere| {
                list.child(label("Other categories".into(), None))
                    .child(elsewhere)
            })
            .into_any_element()
    }

    /// `hits` as a list, nested under rows named by `page`. Clicking a row shows it in place.
    pub(super) fn results(
        &self,
        hits: &[Hit],
        page: impl Fn(&Hit) -> SharedString,
        cx: &mut Context<Self>,
    ) -> Option<NavList> {
        let first = hits.first()?;
        let mut items = Vec::new();
        let mut targets: Vec<(Spot, Option<usize>)> = Vec::new();
        for hit in hits {
            let spot = Spot {
                category: hit.category,
                page: hit.page,
            };
            if targets.last().is_none_or(|(last, _)| *last != spot) {
                items.push(NavItem::new(page(hit)));
                targets.push((spot, None));
            }
            items.push(NavItem {
                label: hit.setting.name().into(),
                matches: hit.matches.clone(),
                nested: true,
            });
            targets.push((spot, Some(hit.index)));
        }
        let id = if first.category == self.home() {
            "here"
        } else {
            "elsewhere"
        };
        Some(NavList::new(id, items).on_select(view_callback_with(
            cx,
            move |view: &mut Self, index: usize, _, cx| {
                let (spot, setting) = targets[index];
                view.show_after_search(spot, setting, cx)
            },
        )))
    }

    /// `setting`'s row in `scope`, tagged with the project's name when the project changes it.
    fn row(
        &self,
        setting: &'static dyn AnySetting,
        scope: Scope,
        hit: Option<&Hit>,
        (menus, lists): (&SettingMenus, &Lists),
        cx: &App,
    ) -> SettingRow {
        let desktop = Desktop::global(cx);
        let (note, link, warning) = match setting.note(scope, cx) {
            Some(Note::Info(note)) => (Some(note), None, None),
            Some(Note::File { label, path }) => match &desktop.file_manager {
                Some(file_manager) => (Some(label), Some((path, file_manager.name.clone())), None),
                None => {
                    let note = format!("{label} {}", desktop.shown(&path));
                    (Some(note.into()), None, None)
                }
            },
            Some(Note::Warning(warning)) => (None, None, Some(warning)),
            None => (None, None, None),
        };
        let changed = setting.changed_from(scope, cx);
        let state = setting.state(scope, cx);
        let (control, below) = (lists.row(setting, &state, scope))
            .unwrap_or_else(|| (setting_control(setting, &state, scope.into(), menus), None));
        let row = SettingRow::new(
            setting.key(),
            setting.name(),
            setting.description(),
            control,
        )
        .below(below)
        .matches(hit.map(|hit| hit.matches.clone()).unwrap_or_default())
        .note(note)
        .warning(warning)
        .tag(self.project_name(scope).filter(|_| changed.is_some()))
        .changed_from(changed)
        .on_reset(move |_, cx| setting.reset(scope, cx));
        match link {
            Some((path, file_manager)) => row.link(
                desktop.shown(&path),
                format!("Click to open in {file_manager}"),
                move |_, cx| desktop.open_in_file_manager(&path, cx),
            ),
            None => row,
        }
    }

    /// `category`'s heading and its pages, each one child of the scroll with its anchor. The
    /// heading is part of the first page, so it's current while the heading shows.
    pub(super) fn category_page(
        &self,
        outline: &[Category],
        category: usize,
        cx: &mut Context<Self>,
    ) -> Vec<(Anchor, AnyElement)> {
        let Some(entry) = outline.get(category) else {
            return Vec::new();
        };
        let controls = (&SettingMenus::new(&self.menus, cx), &Lists::new(self, cx));
        entry
            .pages
            .iter()
            .enumerate()
            .map(|(index, page)| {
                let spot = Spot {
                    category,
                    page: index,
                };
                let tracked = category == self.current.category;
                let run_configs = page.run_configs.and_then(|kind| {
                    let (_, view) = self.run_configs.iter().find(|(known, _)| *known == kind)?;
                    Some(div().mt_1p5().child(view.clone()))
                });
                let cards =
                    page.card_ranges()
                        .into_iter()
                        .enumerate()
                        .map(|(card, (label, range))| {
                            let rows = range.map(|place| {
                                div()
                                    .relative()
                                    .child(self.row(
                                        page.settings[place],
                                        entry.scope,
                                        None,
                                        controls,
                                        cx,
                                    ))
                                    .when(tracked, |row| {
                                        row.child(self.setting_marker(spot, place))
                                    })
                            });
                            let id = ("page", (category * 100 + index) * 10 + card);
                            div()
                                .children(label.map(CardLabel::new))
                                .when(label.is_none(), |card| card.mt_1p5())
                                .child(Card::new(id).rows(rows))
                        });
                let block = div()
                    .when(index == 0, |block| {
                        block.child(CategoryHeading::new(
                            entry.icon,
                            entry.name,
                            entry.description,
                        ))
                    })
                    .child(match index {
                        0 => PageHeading::new(page.name).first(),
                        _ => PageHeading::new(page.name),
                    })
                    .children(cards)
                    .children(run_configs)
                    .into_any_element();
                (Anchor::Page(spot), block)
            })
            .collect()
    }

    /// The matching settings, the home category's under its heading and the others' under
    /// their names, in the list's order.
    pub(super) fn matching(
        &self,
        outline: &[Category],
        hits: &Hits,
        cx: &mut Context<Self>,
    ) -> Vec<(Anchor, AnyElement)> {
        let colors = &cx.theme().colors;
        let density = cx.density();
        if hits.is_empty() {
            return vec![(
                Anchor::Other,
                div()
                    .pt_7()
                    .px(density.row_padding)
                    .typeset(density.body)
                    .text_color(colors.text_faint)
                    .child(format!("No settings match {}", self.query(cx)))
                    .into_any_element(),
            )];
        }
        let controls = (&SettingMenus::new(&self.menus, cx), &Lists::new(self, cx));
        let card = |id: &'static str, hits: &[&Hit], cx: &App| {
            let rows = hits.iter().map(|hit| {
                let scope = outline[hit.category].scope;
                self.row(hit.setting, scope, Some(hit), controls, cx)
            });
            Card::new(id).rows(rows)
        };
        let mut blocks = Vec::new();
        if !hits.here.is_empty() {
            let home = &outline[self.home()];
            let here: Vec<&Hit> = hits.here.iter().collect();
            blocks.push((
                Anchor::Other,
                div()
                    .child(CategoryHeading::new(home.icon, home.name, home.description))
                    .child(div().mt_2().child(card("here", &here, cx)))
                    .into_any_element(),
            ));
        }
        if !hits.elsewhere.is_empty() {
            blocks.push((
                Anchor::Other,
                div()
                    .mt_6()
                    .pt_3p5()
                    .border_t_1()
                    .border_color(colors.border_subtle)
                    .px(density.row_padding)
                    .typeset(density.label)
                    .text_color(colors.text_faint)
                    .child("OTHER CATEGORIES")
                    .into_any_element(),
            ));
            let mut start = 0;
            while start < hits.elsewhere.len() {
                let category = hits.elsewhere[start].category;
                let group: Vec<&Hit> = hits.elsewhere[start..]
                    .iter()
                    .take_while(|hit| hit.category == category)
                    .collect();
                start += group.len();
                let entry = &outline[category];
                blocks.push((
                    Anchor::Other,
                    div()
                        .child(CategoryHeading::new(entry.icon, entry.name, "").compact())
                        .child(div().mt_1p5().child(card(entry.name, &group, cx)))
                        .into_any_element(),
                ));
            }
        }
        blocks
    }
}
