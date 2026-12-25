//! The main view, or each half of it once it's split: the open tabs, then the selected tab's
//! content. A file's is where it is, how it's shown, then the file in the editor.

use std::{collections::HashMap, path::Path};

use components::{Breadcrumb, DiffStat, Icon, IconName, PanelMessage, SegmentedControl, TabBar};
use gpui::{AnyElement, App, Context, SharedString, div, prelude::*};
use model::{FileChange, FileKey, Load, Opened, Source, short_sha};
use strum::VariantArray;
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{
    MainView,
    tabs::{FileTab, Tab, TabId},
};
use crate::project::tab_options::{PATH_ROW, SHIFT_CLOSES, TABS, TabsMode};
use crate::{editor::Mode, file_icon::file_icon, view_callback, view_callback_with};

impl MainView {
    /// The halves, once the view is split, or else the one main view.
    pub(in crate::project) fn render_main_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.forget_ended_tab_drag(cx);
        let halves = self.render_halves(Self::render_half, cx);
        halves.unwrap_or_else(|| self.render_half(false, cx))
    }

    /// The tabs and the selected tab's content, of the half used last unless `quiet`.
    fn render_half(&self, quiet: bool, cx: &mut Context<Self>) -> AnyElement {
        let scope = self.worktree.scope();
        let mode = TABS.get_in(scope, cx);
        let path_row = mode == TabsMode::Off || PATH_ROW.get_in(scope, cx);
        let file = match self.half.tabs.selected() {
            Some(Tab::File(tab)) => self
                .worktree
                .file(&tab.key, cx)
                .map(|file| (tab.key.clone(), file)),
            _ => None,
        };
        let content = match (self.half.tabs.selected(), &file) {
            (Some(Tab::Item(item)), _) => Some(item.view().into_any_element()),
            (Some(Tab::File(_)), Some((key, file))) => {
                Some(self.render_file(key, file, path_row, cx).into_any_element())
            }
            _ => None,
        };
        let row = (mode != TabsMode::Off && self.half.tabs.len() > 0).then(|| {
            let controls = file
                .as_ref()
                .filter(|_| !path_row)
                .map(|(key, file)| self.file_controls(key, file, cx));
            self.render_tab_bar(mode, path_row, cx)
                .quiet(quiet)
                .when_some(controls, |row, controls| {
                    row.trailing(div().flex().items_center().gap_2().children(controls))
                })
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .bg(cx.theme().colors.surface_app)
            .children(row)
            .children(self.tab_menu(cx).filter(|_| !quiet))
            .child(
                div()
                    .debug_selector(|| match quiet {
                        false => "content".into(),
                        true => "quiet-content".into(),
                    })
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .on_drag_move(cx.listener(Self::follow_drag_over_content))
                    .on_drop(cx.listener(Self::drop_on_content))
                    .child(match content {
                        Some(content) => div().flex().flex_col().flex_1().min_h_0().child(content),
                        None => {
                            let density = cx.density();
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .typeset(density.small)
                                .text_color(cx.theme().colors.text_faint)
                                .child("Nothing selected")
                        }
                    })
                    .children(self.render_split_zone(cx)),
            )
            .into_any_element()
    }

    fn render_tab_bar(&self, mode: TabsMode, path_row: bool, cx: &mut Context<Self>) -> TabBar {
        let mut names = HashMap::<_, usize>::new();
        for tab in self.half.tabs.iter() {
            if let Tab::File(tab) = tab {
                *names.entry(tab.key.path.file_name()).or_default() += 1;
            }
        }
        let tabs = self.half.tabs.iter().map(|tab| match tab {
            Tab::File(tab) => {
                let shared = names[&tab.key.path.file_name()] > 1;
                self.file_tab(tab, shared, cx)
                    .preview(tab.preview && mode == TabsMode::Preview)
                    .when(!path_row, |row| row.tooltip(self.tab_tooltip(tab, cx)))
            }
            Tab::Item(item) => components::Tab::new(item.label(cx))
                .leading(Icon::new(item.icon(cx)).size(IconSize::Medium))
                .unsaved(item.unsaved(cx))
                .when_some(item.sha(cx), components::Tab::sha),
        });
        let editor = self.half.editor.clone();
        let ids: Vec<TabId> = self.half.tabs.iter().map(Tab::id).collect();
        TabBar::new(Self::tab_bar_id(&editor), tabs.collect::<Vec<_>>())
            .selected(self.half.tabs.selected_index())
            .held(self.held_tab())
            .shift_closes(SHIFT_CLOSES.get_in(self.worktree.scope(), cx))
            .on_select(view_callback_with(
                cx,
                |this: &mut Self, index, window, cx| this.pick_tab(index, window, cx),
            ))
            .on_close(view_callback_with(
                cx,
                |this: &mut Self, index, window, cx| this.close_tab(index, window, cx),
            ))
            .on_keep(view_callback_with(cx, |this: &mut Self, index, _, cx| {
                this.keep_tab(index, cx)
            }))
            .on_menu(view_callback_with(
                cx,
                |this: &mut Self, (index, position), window, cx| {
                    this.open_tab_menu(index, position, window, cx)
                },
            ))
            .on_lift(view_callback_with(
                cx,
                move |this: &mut Self, index: usize, _, cx| this.lift_tab(ids[index].clone(), cx),
            ))
            .on_drop(view_callback_with(
                cx,
                move |this: &mut Self, at, window, cx| this.drop_tab(&editor, at, window, cx),
            ))
    }

    /// A file's tab: its name, with its folder when another tab shares the name, and the commit
    /// it's from.
    fn file_tab(&self, tab: &FileTab, shared: bool, cx: &App) -> components::Tab {
        let FileKey { source, path } = &tab.key;
        let name = path.file_name().map_or_else(
            || SharedString::from(path.display().to_string()),
            |name| name.to_string_lossy().into_owned().into(),
        );
        let folder = path
            .parent()
            .and_then(Path::file_name)
            .map(|folder| folder.to_string_lossy().into_owned());
        let conflicted = self
            .worktree
            .file(&tab.key, cx)
            .is_some_and(|file| file.is_conflicted());
        components::Tab::new(name)
            .leading(file_icon(path, &self.worktree.projects, cx))
            .unsaved(tab.unsaved(cx))
            .when_some(folder.filter(|_| shared), components::Tab::detail)
            .when_some(
                match source {
                    Source::Commit(sha) => Some(short_sha(sha).to_owned()),
                    Source::Uncommitted => None,
                },
                components::Tab::sha,
            )
            .when(conflicted, |tab| {
                tab.label_color(|colors| colors.diff_removed)
            })
    }

    /// What resting on a file's tab shows while the path row doesn't: its path, then the symbol
    /// picked in it when it's selected.
    fn tab_tooltip(&self, tab: &FileTab, cx: &App) -> String {
        let path = tab.key.path.display();
        let symbol = (self.selected() == Some(&tab.key))
            .then(|| self.worktree.file(&tab.key, cx))
            .flatten()
            .and_then(|file| Some(file.symbols.get(self.half.selected_symbol?)?.name.clone()));
        match symbol {
            Some(symbol) => format!("{path} › {symbol}"),
            None => path.to_string(),
        }
    }

    /// The selected file, under the path row unless `path_row` is off.
    fn render_file(
        &self,
        key: &FileKey,
        file: &FileChange,
        path_row: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let controls = path_row.then(|| self.file_controls(key, file, cx));
        let colors = &cx.theme().colors;
        let density = cx.density();
        let unsaved = (self.half.editor.read(cx).document())
            .is_some_and(|document| document.read(cx).is_dirty());
        let body = match self.selected_opened() {
            Some(Load::Ready(Opened::Binary)) => div()
                .p_3()
                .typeset(density.small)
                .text_color(colors.text_faint)
                .child("Binary file")
                .into_any_element(),
            Some(Load::Failed(why)) => {
                let title = format!("Couldn't open {}", file.name());
                let key = key.clone();
                PanelMessage::failed("file-message", title, why.clone())
                    .on_retry(view_callback(cx, move |this: &mut Self, _, cx| {
                        this.open(key.clone(), cx)
                    }))
                    .into_any_element()
            }
            _ => self.half.editor.clone().into_any_element(),
        };
        let path_row = controls.map(|controls| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(density.row_height + dp(8.))
                .pl_3()
                .pr_2()
                .border_b_1()
                .border_color(colors.border_subtle)
                .typeset(density.small)
                .text_color(colors.text_faint)
                .child(
                    div().flex().flex_1().min_w_0().child(
                        Breadcrumb::new(self.crumbs(&key.source, file, unsaved, cx))
                            .fade_start(|colors| colors.surface_app),
                    ),
                )
                .children(controls)
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(path_row)
            .child(div().flex_1().min_h_0().child(body))
    }

    /// What the file's conflicts are, how it's shown, and how much it changes.
    fn file_controls(
        &self,
        key: &FileKey,
        file: &FileChange,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let editor = self.half.editor.read(cx);
        let (mode, panes) = (editor.mode(), editor.shows_panes());
        let mut controls = Vec::new();
        controls.extend(self.render_conflict_controls(key, file, cx));
        controls.extend(self.render_conflict_layout(cx));
        // The three panes show the whole file whatever the mode.
        if !panes {
            controls.push(
                SegmentedControl::icons(
                    "editor-mode",
                    Mode::VARIANTS.iter().map(|mode| mode.icon()),
                    Mode::VARIANTS.iter().position(|&each| each == mode),
                )
                .tooltips(Mode::VARIANTS.iter().map(|mode| mode.label()))
                .on_select(view_callback_with(
                    cx,
                    move |this: &mut Self, index: usize, _, cx| {
                        this.pick_mode(Mode::VARIANTS[index], cx)
                    },
                ))
                .into_any_element(),
            );
        }
        controls.push(DiffStat::new(file.added, file.removed).into_any_element());
        controls
    }

    /// The commit, if the file is in one, its folders, its name with whether it has unsaved
    /// edits, then the selected symbol.
    fn crumbs(
        &self,
        source: &Source,
        file: &FileChange,
        unsaved: bool,
        cx: &App,
    ) -> Vec<AnyElement> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let symbol = self
            .half
            .selected_symbol
            .and_then(|index| file.symbols.get(index));
        let mut crumbs = Vec::new();
        if let Source::Commit(sha) = source {
            crumbs.push(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Icon::new(IconName::GitCommitHorizontal)
                            .size(IconSize::Small)
                            .color(colors.text_faint),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.code.clone())
                            .text_color(colors.text_muted)
                            .child(short_sha(sha).to_owned()),
                    )
                    .into_any_element(),
            );
        }
        if let Some(folder) = file.path.parent() {
            crumbs.extend(folder.components().map(|folder| {
                div()
                    .child(folder.as_os_str().to_string_lossy().into_owned())
                    .into_any_element()
            }));
        }
        crumbs.push(
            div()
                .flex()
                .items_center()
                .text_color(if symbol.is_some() {
                    colors.text_muted
                } else {
                    colors.text_strong
                })
                .child(file.name())
                .when(unsaved, |name| {
                    name.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(dp(5.))
                            .ml(dp(6.))
                            .text_color(colors.text_muted)
                            .child(div().size(dp(6.)).rounded_full().bg(colors.text_muted))
                            .child("Unsaved"),
                    )
                })
                .into_any_element(),
        );
        if let Some(symbol) = symbol {
            crumbs.push(
                div()
                    .font_family(theme.fonts.code.clone())
                    .text_color(colors.text_strong)
                    .child(symbol.name.clone())
                    .into_any_element(),
            );
        }
        crumbs
    }
}
