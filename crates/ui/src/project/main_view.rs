//! The main view: the open tabs, then the selected tab's content. A file's is where it is, how
//! it's shown, then the file in the editor.

use std::{collections::HashMap, path::Path};

use components::{
    Breadcrumb, DiffStat, FileIcon, Icon, IconName, PanelMessage, SegmentedControl, TabBar,
};
use gpui::{AnyElement, App, Context, SharedString, div, prelude::*};
use model::{FileChange, FileKey, Load, Opened, Source, short_sha};
use strum::VariantArray;
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{
    ProjectView,
    tabs::{FileTab, Tab},
};
use crate::{editor::Mode, view_callback, view_callback_with};

impl ProjectView {
    pub(super) fn render_main_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.tabs.selected() {
            Some(Tab::Item(item)) => Some(item.view().into_any_element()),
            Some(Tab::File(tab)) => self
                .file(&tab.key, cx)
                .map(|file| self.render_file(&tab.key, file, cx).into_any_element()),
            None => None,
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .bg(cx.theme().colors.surface_app)
            .children((self.tabs.len() > 0).then(|| self.render_tab_bar(cx)))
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
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> TabBar {
        let mut names = HashMap::<_, usize>::new();
        for tab in self.tabs.iter() {
            if let Tab::File(tab) = tab {
                *names.entry(tab.key.path.file_name()).or_default() += 1;
            }
        }
        let tabs = self.tabs.iter().map(|tab| match tab {
            Tab::File(tab) => {
                let shared = names[&tab.key.path.file_name()] > 1;
                self.file_tab(tab, shared, cx)
            }
            Tab::Item(item) => components::Tab::new(item.label(cx))
                .leading(Icon::new(item.icon(cx)).size(IconSize::Medium))
                .unsaved(item.unsaved(cx)),
        });
        TabBar::new("tabs", tabs.collect::<Vec<_>>())
            .selected(self.tabs.selected_index())
            .on_select(view_callback_with(cx, |this: &mut Self, index, _, cx| {
                this.select_tab(index, cx)
            }))
            .on_close(view_callback_with(cx, |this: &mut Self, index, _, cx| {
                this.close_tab(index, cx)
            }))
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
            .file(&tab.key, cx)
            .is_some_and(|file| file.is_conflicted());
        components::Tab::new(name.clone())
            .leading(FileIcon::file(&name))
            .tooltip(path.display().to_string())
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

    /// Where the selected file is and how it's shown, then the file.
    fn render_file(
        &self,
        key: &FileKey,
        file: FileChange,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let editor = self.editor.read(cx);
        let mode = editor.mode();
        let panes = editor.shows_panes();
        let unsaved = editor
            .document()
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
            _ => self.editor.clone().into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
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
                            Breadcrumb::new(self.crumbs(&key.source, &file, unsaved, cx))
                                .fade_start(|colors| colors.surface_app),
                        ),
                    )
                    .children(self.render_conflict_controls(key, &file, cx))
                    .children(self.render_conflict_layout(cx))
                    // The three panes show the whole file whatever the mode.
                    .when(!panes, |header| {
                        header.child(
                            SegmentedControl::icons(
                                "editor-mode",
                                Mode::VARIANTS.iter().map(|mode| mode.icon()),
                                Mode::VARIANTS.iter().position(|&each| each == mode),
                            )
                            .tooltips(Mode::VARIANTS.iter().map(|mode| mode.label()))
                            .on_select(view_callback_with(
                                cx,
                                move |this: &mut Self, index: usize, _, cx| {
                                    this.set_editor_mode(Mode::VARIANTS[index], cx)
                                },
                            )),
                        )
                    })
                    .child(DiffStat::new(file.added, file.removed)),
            )
            .child(div().flex_1().min_h_0().child(body))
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
