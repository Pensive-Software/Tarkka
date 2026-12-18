//! The timeline: the work stashed on the branch, the uncommitted work and its files, then the
//! branch's commits and the base's before them, each commit opening on its files.

use std::sync::Arc;

use components::{
    Button, ButtonStyle, FadeText, Icon, IconName, RingFill, SegmentedControl, StatusRing,
    TimelineLine, TimelineNode, TimelineRow,
};
use gpui::{
    AnyElement, App, Context, ListAlignment, ListState, MouseButton, MouseDownEvent, Pixels,
    SharedString, Window, div, list, prelude::*, px,
};
use model::{Amended, Changes, Commit, Discarded, FileKey, Source, Staging, short_sha};
use strum::VariantArray;
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use super::{
    ChangesEvent, ChangesPanel,
    files::{FileRow, file_rows},
    menu::ChangesMenu,
};
use crate::{
    list_splice::splice_keyed, popover, project::FileLayout, smooth_scroll::SmoothScroll,
    view_callback, view_callback_with,
};

/// How far past the panel the timeline lays out rows, so scrolling doesn't show gaps.
#[expect(
    clippy::disallowed_methods,
    reason = "measured against the viewport in pixels"
)]
const OVERDRAW: Pixels = px(200.);
/// The base's commits shown under the branch's until Expand, the last of them fading.
const EARLIER_FOLDED: usize = 4;

/// How many of the base's commits Git lists: all of them when `expanded`, or else one more than
/// shows, to tell whether there are more to expand.
pub(super) fn earlier_to_read(expanded: bool) -> usize {
    if expanded {
        usize::MAX
    } else {
        EARLIER_FOLDED + 1
    }
}

impl ChangesPanel {
    pub fn set_layout(&mut self, layout: FileLayout, cx: &mut Context<Self>) {
        self.layout = layout;
        cx.emit(ChangesEvent::LayoutChanged);
        cx.notify();
    }

    pub fn set_uncommitted_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.uncommitted_open = open;
        cx.notify();
    }

    /// Shows every earlier commit, up to as many as Git lists, or folds them back to the first
    /// few.
    pub fn set_earlier_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.earlier_expanded = expanded;
        let count = earlier_to_read(expanded);
        let worktree = self.worktree.clone();
        self.projects
            .update(cx, |projects, cx| projects.set_earlier(worktree, count, cx));
        cx.notify();
    }

    /// Opens the commit with `sha`, or closes it when it's already open. Opening one folds the
    /// uncommitted files and picks its first file.
    pub fn toggle_commit(&mut self, sha: SharedString, cx: &mut Context<Self>) {
        if self.is_open(&sha) {
            self.close_commit(cx);
        } else {
            let first = self
                .changes(cx)
                .commit(&sha)
                .and_then(|commit| commit.files.first().map(|file| file.path.clone()));
            self.uncommitted_open = false;
            if let Some(path) = first {
                let key = FileKey {
                    source: Source::Commit(sha.clone()),
                    path,
                };
                cx.emit(ChangesEvent::Picked { key, symbol: None });
            }
            self.open_commit = Some(sha);
        }
        cx.notify();
    }

    pub(crate) fn close_commit(&mut self, cx: &mut Context<Self>) {
        self.open_commit = None;
        cx.notify();
    }

    fn is_open(&self, sha: &SharedString) -> bool {
        self.open_commit.as_ref() == Some(sha)
    }

    pub(super) fn is_folded(&self, key: &FileKey) -> bool {
        self.folded.contains(key)
    }

    pub(super) fn toggle_folded(&mut self, key: FileKey) {
        match self.folded.iter().position(|folded| *folded == key) {
            Some(position) => {
                self.folded.remove(position);
            }
            None => self.folded.push(key),
        }
    }

    /// Tracks the commit title under the pointer, whose fade must end in the hover color.
    fn hover_commit(&mut self, sha: SharedString, hovered: bool) {
        if hovered {
            self.hovered_commit = Some(sha);
        } else if self.hovered_commit.as_ref() == Some(&sha) {
            self.hovered_commit = None;
        }
    }

    /// Stages everything, or unstages everything once all of it is staged.
    fn toggle_all_staged(&mut self, cx: &mut Context<Self>) {
        let all = self.changes(cx).staging() == Staging::Staged;
        self.set_all_staged(!all, cx);
    }

    pub fn set_all_staged(&mut self, staged: bool, cx: &mut Context<Self>) {
        if !self.trusted_or_ask(cx) {
            return;
        }
        let worktree = self.worktree.clone();
        self.projects.update(cx, |projects, cx| {
            projects.set_all_staged(&worktree, staged, cx)
        });
    }

    /// Scrolls the timeline to its last row, as the wheel would.
    #[cfg(test)]
    pub(crate) fn scroll_timeline_to_end(&self) {
        let list = &self.timeline.list;
        list.scroll_to_reveal_item(list.item_count().saturating_sub(1));
    }

    /// Lays out the timeline's rows again when what they show changed, and tells the list which
    /// ones to measure again.
    pub(super) fn update_timeline(&mut self, changes: &Arc<Changes>, window: &Window, cx: &App) {
        let metrics = RowMetrics::of(window, cx);
        if self
            .timeline
            .measured_at
            .replace(metrics)
            .is_some_and(|measured| measured != metrics)
        {
            self.timeline.list.remeasure();
        }
        let state = self.worktree_state.read(cx);
        let inputs = TimelineInputs {
            changes: changes.clone(),
            branch: self.branch(cx),
            discarded: state.discarded().cloned().collect(),
            amended: state.amended().cloned(),
            merges: self.shows_merges(cx),
            layout: self.layout,
            uncommitted_open: self.uncommitted_open,
            earlier_expanded: self.earlier_expanded,
            open_commit: self.open_commit.clone(),
            folded: self.folded.clone(),
        };
        if self.timeline.inputs.as_ref() == Some(&inputs) {
            return;
        }
        let items = timeline_items(changes, &inputs);
        splice_keyed(&self.timeline.list, &self.timeline.items, &items);
        self.timeline.items = items;
        self.timeline.inputs = Some(inputs);
    }

    pub(super) fn timeline(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .size_full()
            .child(
                list(
                    self.timeline.list.clone(),
                    cx.processor(|this, index, _, cx| {
                        // The list lays each row out on its own, so it must ask for the
                        // width.
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .child(this.render_item(index, cx))
                            .into_any_element()
                    }),
                )
                .size_full(),
            )
            .child(
                (self.timeline.scroll)
                    .wheel_layer_then(cx, popover::close_on_scroll::<ChangesMenu, _>(cx)),
            )
    }

    /// Draws the timeline's row at `index`, which the list asks for only while it's on screen.
    fn render_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.timeline.items.get(index).cloned() else {
            return div().into_any_element();
        };
        let changes = self.changes(cx);
        match item {
            Item::Stashed => self.stashed(&changes, cx),
            Item::Uncommitted => self.uncommitted(&changes, cx).into_any_element(),
            Item::UncommittedFile(row) => file_line(
                TimelineLine::Dashed,
                self.render_file_row(&Source::Uncommitted, &changes.uncommitted, &row, cx),
            )
            .into_any_element(),
            Item::Discarded(sha) => {
                file_line(TimelineLine::Dashed, self.discarded_line(&sha, cx)).into_any_element()
            }
            Item::Amended(replaced) => {
                file_line(TimelineLine::Solid, self.amended_line(&replaced, cx)).into_any_element()
            }
            Item::Head => marker("HEAD", TimelineLine::Dashed, cx).into_any_element(),
            Item::Origin => {
                let remote = changes
                    .upstream
                    .as_ref()
                    .map(|upstream| upstream.remote.clone());
                marker(remote.unwrap_or_default(), TimelineLine::Solid, cx).into_any_element()
            }
            Item::Commit { sha, era, .. } => match changes.commit(&sha) {
                Some(commit) => self.commit_row(commit, era, cx),
                None => div().into_any_element(),
            },
            Item::CommitFile { sha, era, row } => {
                let files = changes.commit(&sha).map_or(&[][..], |commit| &commit.files);
                let source = Source::Commit(sha);
                file_line(
                    TimelineLine::Solid,
                    self.render_file_row(&source, files, &row, cx),
                )
                .when(era == Era::Fading, |row| row.opacity(0.4))
                .into_any_element()
            }
            // A fading commit's line fades out under its files instead.
            Item::CommitFilesEnd { era: Era::Fading } => TimelineRow::new()
                .h(dp(24.))
                .above(TimelineLine::Fade)
                .opacity(0.4)
                .into_any_element(),
            Item::CommitFilesEnd { .. } => TimelineRow::new()
                .h(dp(8.))
                .line(TimelineLine::Solid)
                .into_any_element(),
            Item::End => TimelineRow::new()
                .h(dp(24.))
                .above(TimelineLine::Fade)
                .node_y(dp(24.))
                .into_any_element(),
            Item::EarlierToggle => self.earlier_toggle(cx),
        }
    }

    fn uncommitted(&self, changes: &Changes, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let total = changes.uncommitted.len();
        let fill = match changes.staging() {
            Staging::Unstaged => RingFill::Empty,
            Staging::Partly => RingFill::Half,
            Staging::Staged => RingFill::Full,
        };
        let ring = StatusRing::new("stage-all", fill)
            .color(|colors| colors.diff_modified)
            .size(dp(14.));
        let ring = if total > 0 {
            ring.on_click(view_callback(cx, |this: &mut Self, _, cx| {
                this.toggle_all_staged(cx)
            }))
        } else {
            ring
        };
        let open = self.uncommitted_open;
        let layout = FileLayout::VARIANTS
            .iter()
            .position(|layout| *layout == self.layout);
        TimelineRow::new()
            .items_center()
            .h(density.row_height + dp(8.))
            .below(TimelineLine::Dashed)
            .node(TimelineNode::Mark(ring.into_any_element()))
            .child(
                // What doesn't fit wraps to a line the row clips, the word files first and then the
                // count. Only then does the name shorten.
                div()
                    .id("uncommitted")
                    .flex()
                    .flex_wrap()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .items_center()
                    .gap_1()
                    .h(density.row_height)
                    .ml_1()
                    .px_1()
                    .rounded(density.radius_md)
                    .hover(|label| label.bg(colors.surface_raised))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_uncommitted_open(!open, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap_1()
                            .h(density.row_height)
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .typeset(density.body)
                                    .text_color(colors.text_strong)
                                    .child("Uncommitted"),
                            )
                            .when(total > 0, |name| {
                                name.child(
                                    Icon::new(if open {
                                        IconName::ChevronDown
                                    } else {
                                        IconName::ChevronRight
                                    })
                                    .size(IconSize::Small)
                                    .color(colors.text_faint),
                                )
                            }),
                    )
                    .when(!open || total == 0, |label| {
                        let count = |text: SharedString| {
                            div()
                                .flex()
                                .items_center()
                                .h(density.row_height)
                                .whitespace_nowrap()
                                .typeset(density.small)
                                .text_color(colors.text_faint)
                                .child(text)
                        };
                        let (number, unit) = match total {
                            0 => ("none".into(), None),
                            1 => ("1".into(), Some("file".into())),
                            total => (total.to_string().into(), Some("files".into())),
                        };
                        label
                            .child(count(number).ml_0p5())
                            .children(unit.map(count))
                    }),
            )
            .children(self.more_button(changes.offers_stash(), cx))
            .child(
                SegmentedControl::icons(
                    "file-layout",
                    FileLayout::VARIANTS.iter().map(|layout| layout.icon()),
                    layout,
                )
                .tooltips(FileLayout::VARIANTS.iter().map(|layout| layout.label()))
                .on_select(view_callback_with(
                    cx,
                    |this: &mut Self, index: usize, _, cx| {
                        this.set_layout(FileLayout::VARIANTS[index], cx)
                    },
                )),
            )
    }

    /// Expand under the first few earlier commits, or Collapse under all of them.
    fn earlier_toggle(&self, cx: &mut Context<Self>) -> AnyElement {
        let expanded = self.earlier_expanded;
        TimelineRow::new()
            .pt_1()
            .pb_2()
            .child(
                div().ml_1().child(
                    Button::new("earlier", if expanded { "Collapse" } else { "Expand" })
                        .style(ButtonStyle::Outline)
                        .small()
                        .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                            this.set_earlier_expanded(!expanded, cx)
                        })),
                ),
            )
            .into_any_element()
    }

    fn commit_row(&self, commit: &Commit, era: Era, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let density = cx.density().clone();
        let open = self.is_open(&commit.sha);
        let rewritable = self.rewritable(cx);
        let newest = rewritable.is_some_and(|newest| newest.sha == commit.sha);
        let menu_open = newest && self.commit_menu_open();
        let hovered = menu_open || self.hovered_commit.as_ref() == Some(&commit.sha);
        let sha = commit.sha.clone();
        let title = div()
            .id(sha.clone())
            .debug_selector(|| format!("commit:{}", commit.title))
            .flex()
            .gap_1p5()
            .ml_1()
            .px_1()
            .rounded(density.radius_md)
            .hover(|title| title.bg(colors.surface_raised))
            .when(menu_open, |title| title.bg(colors.surface_raised))
            .when(newest, |title| {
                title.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_commit_menu(event.position, window, cx)
                    }),
                )
            })
            .on_click(cx.listener({
                let sha = sha.clone();
                move |this, _, _, cx| this.toggle_commit(sha.clone(), cx)
            }))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover_commit(sha.clone(), *hovered);
                cx.notify()
            }))
            .typeset(density.body)
            .text_color(match era {
                Era::Branch if !commit.pushed => colors.text,
                Era::Branch => colors.text_muted,
                Era::Earlier | Era::Fading => colors.text_faint,
            })
            .map(|title| {
                if open {
                    // Open, the whole title shows, wrapped.
                    title.items_start().min_h(density.row_height).py_1().child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(colors.text_strong)
                            .child(commit.title.clone()),
                    )
                } else {
                    let fade = FadeText::new(commit.title.clone());
                    title
                        .items_center()
                        .h(density.row_height)
                        .child(if hovered {
                            fade.background(|colors| colors.surface_raised)
                        } else {
                            fade
                        })
                        .when(commit.description.is_some(), |title| {
                            title.child(description_chip(cx))
                        })
                        .child(div().flex_1())
                }
            })
            .child(
                div()
                    .flex_none()
                    .font_family(cx.theme().fonts.code.clone())
                    .typeset(density.small)
                    .line_height(density.body.line_height)
                    .text_color(colors.text_faint)
                    .child(short_sha(&commit.sha).to_owned()),
            );

        let row = TimelineRow::new().line(TimelineLine::Solid);
        let row = match era {
            // Open, its files carry the line on and fade it out.
            Era::Fading if open => row.opacity(0.4),
            Era::Fading => row.below(TimelineLine::Fade).opacity(0.4),
            Era::Branch | Era::Earlier => row,
        };
        row.node(match era {
            _ if open => TimelineNode::Open,
            Era::Branch => TimelineNode::Commit {
                pushed: commit.pushed,
            },
            Era::Earlier | Era::Fading => TimelineNode::Older,
        })
        .node_y(density.row_height / 2.)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(title)
                .when(open, |body| {
                    body.children(commit.description.clone().map(|description| {
                        div()
                            .ml_1()
                            .px_1()
                            .pb_1p5()
                            .typeset(density.small)
                            .text_color(colors.text_muted)
                            .child(description)
                    }))
                }),
        )
        .into_any_element()
    }
}

/// The work stashed on `branch`, the uncommitted work and its files, with a line where each
/// of `discarded` was, then HEAD, the branch's commits newest first with origin where pushed
/// work starts and a line under one just amended, then the base's from before the branch, as
/// the line fades out. Merge commits are left out unless `merges` says to list them.
fn timeline_items(changes: &Changes, inputs: &TimelineInputs) -> Vec<Item> {
    let (branch, discarded) = (inputs.branch.as_deref(), &inputs.discarded);
    let mut items = Vec::new();
    if let Some(branch) = branch
        && changes.stashes_on(branch).next().is_some()
    {
        items.push(Item::Stashed);
    }
    items.push(Item::Uncommitted);
    if inputs.uncommitted_open {
        let files = &changes.uncommitted;
        let rows = file_rows(inputs.layout, &inputs.folded, &Source::Uncommitted, files);
        let mut rows: Vec<_> = rows.into_iter().map(Item::UncommittedFile).collect();
        for discarded in discarded {
            // Before the file that came after them, or last once that one is gone too.
            let after = |row: &Item| match row {
                Item::UncommittedFile(FileRow::File { index, .. }) => {
                    Some(&files[*index].path) == discarded.before.as_ref()
                }
                _ => false,
            };
            let at = rows.iter().position(after).unwrap_or(rows.len());
            rows.insert(at, Item::Discarded(discarded.sha.clone()));
        }
        items.extend(rows);
    }
    items.push(Item::Head);
    // Git's next read leaves the base's merges out as well, so the folded list still fills.
    let listed = |commit: &&Commit| inputs.merges || !commit.merge;
    let mut origin_shown = changes.upstream.is_none();
    for commit in changes.commits.iter().filter(listed) {
        if commit.pushed && !origin_shown {
            items.push(Item::Origin);
            origin_shown = true;
        }
        commit_items(commit, Era::Branch, inputs, &mut items);
        let amended = inputs.amended.as_ref();
        if let Some(amended) = amended.filter(|amended| amended.commit == commit.sha) {
            items.push(Item::Amended(amended.replaced.clone()));
        }
    }
    let earlier: Vec<_> = changes.earlier.iter().filter(listed).collect();
    let folded = !inputs.earlier_expanded;
    let more = earlier.len() > EARLIER_FOLDED;
    let shown = if folded {
        EARLIER_FOLDED
    } else {
        earlier.len()
    };
    for (index, commit) in earlier.into_iter().take(shown).enumerate() {
        let era = if folded && more && index + 1 == shown {
            Era::Fading
        } else {
            Era::Earlier
        };
        commit_items(commit, era, inputs, &mut items);
    }
    // A fading commit already ends the line.
    if !(folded && more) {
        items.push(Item::End);
    }
    if more {
        items.push(Item::EarlierToggle);
    }
    items
}

/// The commit's row, then its files while it's open.
fn commit_items(commit: &Commit, era: Era, inputs: &TimelineInputs, items: &mut Vec<Item>) {
    let open = inputs.open_commit.as_ref() == Some(&commit.sha);
    items.push(Item::Commit {
        sha: commit.sha.clone(),
        era,
        open,
    });
    if open {
        let source = Source::Commit(commit.sha.clone());
        items.extend(
            file_rows(inputs.layout, &inputs.folded, &source, &commit.files)
                .into_iter()
                .map(|row| Item::CommitFile {
                    sha: commit.sha.clone(),
                    era,
                    row,
                }),
        );
        items.push(Item::CommitFilesEnd { era });
    }
}

/// One row of the timeline. The list draws only the rows on screen, so thousands of files cost
/// no more than a screenful. Rows that compare equal keep their height, so a change measures
/// only the rows that differ.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Item {
    /// What's stashed on the branch, and Pop.
    Stashed,
    /// The node that stages everything, the label that folds the files, and the layout switcher.
    Uncommitted,
    UncommittedFile(FileRow),
    /// What the discard whose stash has this sha took away, and Undo.
    Discarded(SharedString),
    /// The commit with this sha that the amend above replaced, and Undo.
    Amended(SharedString),
    /// The marker where committed work starts.
    Head,
    /// The marker where pushed work starts.
    Origin,
    Commit {
        sha: SharedString,
        era: Era,
        open: bool,
    },
    /// A row of the open commit's files.
    CommitFile {
        sha: SharedString,
        era: Era,
        row: FileRow,
    },
    /// The space under the open commit's files.
    CommitFilesEnd {
        era: Era,
    },
    /// The line fading out under the last commit.
    End,
    /// Expand or Collapse under the earlier commits.
    EarlierToggle,
}

/// The timeline's rows, and what they were laid out from.
pub(super) struct Timeline {
    list: ListState,
    /// Glides `list` for the wheel.
    scroll: SmoothScroll<ListState>,
    items: Vec<Item>,
    /// What `items` came from, to lay them out again only when it changes.
    inputs: Option<TimelineInputs>,
    measured_at: Option<RowMetrics>,
}

impl Timeline {
    pub(super) fn new() -> Self {
        let list = ListState::new(0, ListAlignment::Top, OVERDRAW);
        Self {
            scroll: SmoothScroll::of(list.clone()),
            list,
            items: Vec::new(),
            inputs: None,
            measured_at: None,
        }
    }
}

/// The sizes that set how tall the timeline's rows measure.
#[derive(Clone, Copy, PartialEq)]
struct RowMetrics {
    rem_size: Pixels,
    row_height: Dp,
    body_line_height: Dp,
}

impl RowMetrics {
    fn of(window: &Window, cx: &App) -> Self {
        let density = cx.density();
        Self {
            rem_size: window.rem_size(),
            row_height: density.row_height,
            body_line_height: density.body.line_height,
        }
    }
}

/// Everything the timeline's rows depend on, besides hover and selection, which only change how
/// a row looks.
struct TimelineInputs {
    changes: Arc<Changes>,
    /// The branch whose stashes show.
    branch: Option<SharedString>,
    discarded: Vec<Discarded>,
    amended: Option<Amended>,
    merges: bool,
    layout: FileLayout,
    uncommitted_open: bool,
    earlier_expanded: bool,
    open_commit: Option<SharedString>,
    folded: Vec<FileKey>,
}

impl PartialEq for TimelineInputs {
    fn eq(&self, other: &Self) -> bool {
        // Changes are replaced, never changed in place, while anything else holds them.
        Arc::ptr_eq(&self.changes, &other.changes)
            && self.branch == other.branch
            && self.discarded == other.discarded
            && self.amended == other.amended
            && self.merges == other.merges
            && self.layout == other.layout
            && self.uncommitted_open == other.uncommitted_open
            && self.earlier_expanded == other.earlier_expanded
            && self.open_commit == other.open_commit
            && self.folded == other.folded
    }
}

/// A row of a file list on the timeline, beside `line`.
fn file_line(line: TimelineLine, row: AnyElement) -> TimelineRow {
    TimelineRow::new()
        .line(line)
        .child(div().flex().flex_col().flex_1().min_w_0().child(row))
}

/// Where a commit sits on the timeline, which sets how it's drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Era {
    /// The branch's own.
    Branch,
    /// The base's, from before the branch started.
    Earlier,
    /// The last earlier commit shown while more are folded away.
    Fading,
}

/// A tick on the line with a label, such as HEAD where committed work starts.
fn marker(
    label: impl Into<SharedString>,
    above: TimelineLine,
    cx: &mut Context<ChangesPanel>,
) -> impl IntoElement {
    let colors = &cx.theme().colors;
    let density = cx.density();
    TimelineRow::new()
        .items_center()
        .h(density.row_height + dp(4.))
        .above(above)
        .below(TimelineLine::Solid)
        .node(TimelineNode::Tick)
        .child(
            div()
                .ml_2()
                .font_family(cx.theme().fonts.code.clone())
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(label.into()),
        )
}

/// Marks a commit whose message has more than its title.
fn description_chip(cx: &mut Context<ChangesPanel>) -> impl IntoElement {
    let colors = &cx.theme().colors;
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(dp(18.))
        .h(dp(12.))
        .rounded(cx.density().radius_sm)
        .bg(colors.surface_selected)
        .child(
            Icon::new(IconName::Ellipsis)
                .size(IconSize::Small)
                .color(colors.text_muted),
        )
}

#[cfg(test)]
mod tests {
    use model::fixtures;

    use super::*;

    #[test]
    fn hidden_merges_leave_the_timeline_and_origin_stays_where_pushed_work_starts() {
        let mut changes = fixtures::changes();
        // A pushed merge of the base, under the unpushed commits.
        let mut merge = changes.commits[2].clone();
        (merge.sha, merge.merge) = ("9c4e1a7".into(), true);
        changes.commits.insert(2, merge);
        let changes = Arc::new(changes);
        let rows = |merges| -> Vec<SharedString> {
            let inputs = TimelineInputs {
                changes: changes.clone(),
                branch: None,
                discarded: Vec::new(),
                amended: None,
                merges,
                layout: FileLayout::List,
                uncommitted_open: false,
                earlier_expanded: true,
                open_commit: None,
                folded: Vec::new(),
            };
            let items = timeline_items(&changes, &inputs);
            let rows = items.into_iter().filter_map(|item| match item {
                Item::Origin => Some("origin".into()),
                Item::Commit { sha, .. } => Some(sha),
                _ => None,
            });
            rows.collect()
        };
        let is_merge = |sha: &SharedString| changes.commit(sha).is_some_and(|it| it.merge);
        let shown = rows(true);
        assert_eq!(shown[2..4], ["origin", "9c4e1a7"]);
        let mut without = shown;
        without.retain(|sha| !is_merge(sha));
        assert_eq!(rows(false), without);
    }
}
