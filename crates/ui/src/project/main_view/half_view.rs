//! The main view, or each half of it once it's split: the open tabs, then the selected tab's
//! content. A file's is where it is, how it's shown, then the file in the editor.

use std::{collections::HashMap, path::Path};

use components::{
    Breadcrumb, DiffStat, Icon, IconName, PanelMessage, SegmentedControl, TabBar, Tag, draw_again,
};
use gpui::{AnyElement, App, Context, Div, Entity, SharedString, canvas, div, prelude::*};
use model::{FileChange, FileKey, Load, Opened, short_sha};
use strum::VariantArray;
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use super::{
    MainView,
    half::Half,
    halves::Which,
    markdown_page::MarkdownPage,
    rendered::View,
    tabs::{FileTab, Tab, TabId},
};
use crate::project::tab_options::{PATH_ROW, SHIFT_CLOSES, TABS, TabsMode};
use crate::{
    blame::blame_button, editor::Mode, file_icon::file_icon, read_error, view_callback,
    view_callback_with,
};

/// Marks a file a language server supplies, such as a library's source.
const NOT_IN_PROJECT: &str = "Not in the project";
/// In a half narrower than this, blame and the modes make way for a Markdown file's switch.
const TIGHT: Dp = dp(300.);

impl MainView {
    pub(in crate::project) fn render_main_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.forget_ended_tab_drag(cx);
        match self.halves.split() {
            Some(split) => self.render_halves(split, cx),
            None => self.render_half(Which::First, cx),
        }
    }

    pub(super) fn render_half(&self, which: Which, cx: &mut Context<Self>) -> AnyElement {
        let half = &self.halves[which];
        let quiet = which != self.halves.which_used();
        let scope = self.worktree.scope();
        let mode = TABS.get_in(scope, cx);
        let path_row = mode == TabsMode::Off || PATH_ROW.get_in(scope, cx);
        let file = match half.tabs.selected() {
            Some(Tab::File(tab)) => self
                .worktree
                .file(&tab.key, cx)
                .map(|file| (tab.key.clone(), file)),
            _ => None,
        };
        let content = match (half.tabs.selected(), &file) {
            (Some(Tab::Item(item)), _) => Some(item.view().into_any_element()),
            (Some(Tab::File(_)), Some((key, file))) => Some(
                self.render_file(which, key, file, path_row, cx)
                    .into_any_element(),
            ),
            _ => None,
        };
        let row = (mode != TabsMode::Off && half.tabs.len() > 0).then(|| {
            let controls = file
                .as_ref()
                .filter(|_| !path_row)
                .map(|(key, file)| self.file_controls(half, key, file, cx));
            self.render_tab_bar(half, path_row, cx)
                .quiet(quiet)
                .when_some(controls, |row, controls| {
                    row.trailing(div().flex().items_center().gap_2().children(controls))
                })
        });
        let tight = half.tight.clone();
        let measure = canvas(
            move |bounds, window, _| {
                let is_tight = Dp::from_pixels(bounds.size.width, window.rem_size()) < TIGHT;
                if tight.replace(is_tight) != is_tight {
                    draw_again(window);
                }
            },
            |_, (), _, _| {},
        );
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .bg(cx.theme().colors.surface_app)
            .child(measure.absolute().inset_0())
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

    fn render_tab_bar(&self, half: &Half, path_row: bool, cx: &mut Context<Self>) -> TabBar {
        let mut names = HashMap::<_, usize>::new();
        for tab in half.tabs.iter() {
            if let Tab::File(tab) = tab {
                *names.entry(tab.key.path.file_name()).or_default() += 1;
            }
        }
        let tabs = half.tabs.iter().map(|tab| match tab {
            Tab::File(tab) => {
                let shared = names[&tab.key.path.file_name()] > 1;
                self.file_tab(tab, shared, cx)
                    .preview(tab.preview)
                    .when(!path_row, |row| {
                        let path = tab.key.path.display();
                        row.tooltip(match tab.key.as_supplied() {
                            Some(file) => format!("{path} from {}", file.from),
                            None => path.to_string(),
                        })
                    })
            }
            Tab::Item(item) => components::Tab::new(item.label(cx))
                .leading(Icon::new(item.icon(cx)).size(IconSize::Medium))
                .unsaved(item.unsaved(cx))
                .when_some(item.sha(cx), components::Tab::sha),
        });
        let editor = half.editor.clone();
        let ids: Vec<TabId> = half.tabs.iter().map(Tab::id).collect();
        TabBar::new(Self::tab_bar_id(&editor), tabs.collect::<Vec<_>>())
            .selected(half.tabs.selected_index())
            .held(self.held_tab(half))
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

    /// When another tab has the same name, shows the folder too, or where the file is from when a
    /// language server supplies it.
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
        let detail = match tab.key.as_supplied() {
            Some(file) => Some(file.from.clone()),
            None => folder.map(SharedString::from),
        };
        let conflicted = self
            .worktree
            .file(&tab.key, cx)
            .is_some_and(|file| file.is_conflicted());
        components::Tab::new(name)
            .leading(file_icon(path, &self.worktree.projects, cx))
            .unsaved(tab.unsaved(cx))
            .when_some(detail.filter(|_| shared), components::Tab::detail)
            .when_some(
                source.commit().map(|sha| short_sha(sha).to_owned()),
                components::Tab::sha,
            )
            .when(conflicted, |tab| {
                tab.label_color(|colors| colors.diff_removed)
            })
    }

    fn render_file(
        &self,
        which: Which,
        key: &FileKey,
        file: &FileChange,
        path_row: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let half = &self.halves[which];
        let controls = path_row.then(|| self.file_controls(half, key, file, cx));
        let unsaved =
            (half.editor.read(cx).document()).is_some_and(|document| document.read(cx).is_dirty());
        let body = match half.tabs.selected_file().map(|tab| &tab.opened) {
            Some(Load::Ready(Opened::Binary)) => div()
                .p_3()
                .typeset(cx.density().small)
                .text_color(cx.theme().colors.text_faint)
                .child("Binary file")
                .into_any_element(),
            Some(Load::Failed(why)) => {
                let title = format!("Couldn't open {}", file.name());
                let key = key.clone();
                let retry =
                    view_callback(cx, move |this: &mut Self, _, cx| this.open(key.clone(), cx));
                let problem = read_error::problem("file-problem", title, why, cx).on_retry(retry);
                PanelMessage::problem("file-message", problem).into_any_element()
            }
            _ => {
                let tab = half.tabs.selected_file();
                let page = tab.and_then(|tab| Some((tab.view, tab.page.clone()?)));
                let editor = half.editor.clone();
                match page {
                    None => editor.into_any_element(),
                    Some((View::Page, page)) => page.into_any_element(),
                    Some((_, page)) => self.render_text_and_page(which, page, cx),
                }
            }
        };
        let colors = &cx.theme().colors;
        let density = cx.density();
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
                        Breadcrumb::new(self.crumbs(key, file, unsaved, cx))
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

    fn render_text_and_page(
        &self,
        which: Which,
        page: Entity<MarkdownPage>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let half = &self.halves[which];
        let panes = [
            half.editor.clone().into_any_element(),
            page.into_any_element(),
        ];
        // Every edge hears of a drag, so each half's has a name of its own.
        let names = match which {
            Which::First => ["text-pane", "page-pane", "page-edge"],
            Which::Second => ["text-pane", "page-pane", "second-page-edge"],
        };
        let panes = half.page_edge.render(
            names,
            panes,
            move |this| Some(&mut this.halves[which].page_edge),
            cx,
        );
        div().flex().size_full().child(panes).into_any_element()
    }

    fn file_controls(
        &self,
        half: &Half,
        key: &FileKey,
        file: &FileChange,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        // It has no changes, so nothing to switch or count.
        if key.as_supplied().is_some() {
            return vec![Tag::new(NOT_IN_PROJECT).into_any_element()];
        }
        let mode = half.editor.read(cx).mode();
        let mut controls = Vec::new();
        controls.extend(self.render_conflicts(half, key, file, cx));
        let has_page = self.is_markdown(key, cx) && !file.is_conflicted();
        let view = half.tabs.selected_file().map_or(View::Text, |tab| tab.view);
        // Blame and the modes only change the text.
        if !has_page || (view != View::Page && !half.tight.get()) {
            let failed = half.editor.read(cx).blame_failed(cx);
            controls.push(blame_button(self.worktree.scope(), failed, cx).into_any_element());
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
        // After them, so it stays where it is as they come and go.
        if has_page {
            controls.push(self.view_switch(key, view, cx).into_any_element());
        }
        controls.push(DiffStat::new(file.added, file.removed).into_any_element());
        controls
    }

    fn view_switch(&self, key: &FileKey, view: View, cx: &mut Context<Self>) -> SegmentedControl {
        let key = key.clone();
        let views = [View::Text, View::Both, View::Page];
        SegmentedControl::icons(
            "markdown-view",
            [IconName::Pencil, IconName::Columns2, IconName::BookOpen],
            views.iter().position(|&each| each == view),
        )
        .tooltips(["Text", "Side by side", "Page"])
        .on_select(view_callback_with(
            cx,
            move |this: &mut Self, index, window, cx| {
                this.pick_view(&key, views[index], window, cx)
            },
        ))
    }

    fn crumbs(&self, key: &FileKey, file: &FileChange, unsaved: bool, cx: &App) -> Vec<AnyElement> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let mut crumbs = Vec::new();
        let place = |icon, text: Div| {
            let icon = Icon::new(icon)
                .size(IconSize::Small)
                .color(colors.text_faint);
            let place = div().flex().items_center().gap_1().child(icon);
            place
                .child(text.text_color(colors.text_muted))
                .into_any_element()
        };
        if let Some(sha) = key.source.commit() {
            let sha = div()
                .font_family(theme.fonts.code.clone())
                .child(short_sha(sha).to_owned());
            crumbs.push(place(IconName::GitCommitHorizontal, sha));
        }
        if let Some(supplied) = key.as_supplied() {
            let from = div().child(supplied.from.clone());
            crumbs.push(place(IconName::BookOpen, from));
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
                .text_color(colors.text_strong)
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
        crumbs
    }
}
