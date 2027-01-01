//! The timeline: the work stashed on the branch, the uncommitted work and its files, then the
//! branch's commits and the base's before them, each commit opening on its files.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use components::{
    DrawnApart as _, FadeText, Icon, IconName, SmoothScroll, StatusRing, TimelineLine,
    TimelineNode, TimelineRow, on_line, text_tooltip,
};
use gpui::{
    AnyElement, App, Context, ListAlignment, ListOffset, ListState, MouseButton, MouseDownEvent,
    Pixels, SharedString, StyledText, Window, div, list, prelude::*, px,
};
use model::{
    Amended, Changes, Commit, Discarded, FileChange, FileKey, History, Source, Staging, short_sha,
    skipped_conflicted,
};
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use super::{
    ChangesEvent, ChangesPanel,
    files::{index_in, part_of, ring_fill},
    menu::ChangesMenu,
    search::Found,
};
use crate::{
    changed_files::{Entry, FileLayout, Toggled, outline},
    description::unwrapped,
    list_splice::splice_keyed,
    popover,
    project::Control,
    view_callback,
};

/// How far past the panel the timeline lays out rows, so scrolling doesn't show gaps.
#[expect(
    clippy::disallowed_methods,
    reason = "measured against the viewport in pixels"
)]
const OVERDRAW: Pixels = px(200.);
/// The base's commits shown under the branch's until Expand, the last of them fading.
const EARLIER_FOLDED: usize = 4;
/// How long the list takes to bring the file being read into view, and how far down it puts it.
const FOLLOW: Duration = Duration::from_millis(150);
const REVEALED: f32 = 0.35;

/// How many of the base's commits come with the changes: one more than shows, to tell whether there
/// are more to expand.
pub(super) const EARLIER_READ: usize = EARLIER_FOLDED + 1;

impl ChangesPanel {
    pub fn set_uncommitted_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.uncommitted_open = open;
        self.opening = None;
        cx.notify();
    }

    /// Opening one folds the uncommitted files and any other commit, once its files are read. When
    /// they can't be, it opens without them, and its page says why.
    pub fn toggle_commit(&mut self, sha: SharedString, cx: &mut Context<Self>) {
        if self.is_open(&sha) {
            return self.close_commit(cx);
        }
        cx.emit(ChangesEvent::CommitOpened(sha.clone()));
        let worktree = &self.worktree.path;
        let read = (self.worktree.projects).update(cx, |projects, cx| {
            projects.read_commit(worktree, sha.clone(), cx)
        });
        self.opening = Some(cx.spawn(async move |this, cx| {
            read.await;
            this.update(cx, |this, cx| {
                this.set_uncommitted_open(false, cx);
                this.open_commit = Some(sha);
            })
            .ok();
        }));
    }

    pub(crate) fn close_commit(&mut self, cx: &mut Context<Self>) {
        self.open_commit = None;
        self.opening = None;
        cx.notify();
    }

    fn is_open(&self, sha: &SharedString) -> bool {
        self.open_commit.as_ref() == Some(sha)
    }

    fn toggle_all_staged(&mut self, cx: &mut Context<Self>) {
        let all = self.worktree.changes(cx).staging() == Staging::Staged;
        self.set_all_staged(!all, cx);
    }

    /// Conflicted files aren't staged, and the ring says which.
    pub fn set_all_staged(&mut self, staged: bool, cx: &mut Context<Self>) {
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.set_all_staged(staged, cx));
        if !trusted {
            return;
        }
        let worktree = self.worktree.path.clone();
        let conflicted = self.worktree.projects.update(cx, |projects, cx| {
            projects.set_all_staged(&worktree, staged, cx)
        });
        if let Some(skipped) = skipped_conflicted(&conflicted) {
            self.show_notice(Control::StageAll, skipped, cx);
        }
    }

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
        let state = self.worktree.state.read(cx);
        let layout = FileLayout::shown_in(self.worktree.scope(), cx);
        let inputs = TimelineInputs {
            changes: changes.clone(),
            branch: self.worktree.branch(cx),
            discarded: state.discarded().cloned().collect(),
            amended: state.amended().cloned(),
            reverted: (state.reverted().filter(|it| !it.conflicted)).map(|it| it.sha.clone()),
            merges: self.shows_merges(cx),
            layout,
            // A flat list is the same whatever is being read.
            reading: (self.selected_file.read(cx).key().cloned())
                .filter(|_| layout == FileLayout::Tree),
            toggled: self.toggled.clone(),
            uncommitted_open: self.uncommitted_open,
            history: (self.history().cloned()).filter(|_| self.expanded),
            found: self.found().cloned(),
            open_commit: self.open_commit.clone().map(|sha| OpenCommit {
                files: state.commit_files(&sha).cloned(),
                sha,
            }),
        };
        if self.timeline.inputs.as_ref() == Some(&inputs) {
            return;
        }
        let was = self.timeline.inputs.as_ref();
        self.timeline.follow |= was.is_some_and(|was| was.layout != layout);
        let items = timeline_items(changes, &inputs);
        let searched = |inputs: &TimelineInputs| inputs.found.as_ref().map(|it| it.words.clone());
        let (before, now) = (was.and_then(searched), searched(&inputs));
        if before == now {
            splice_keyed(&self.timeline.list, &self.timeline.items, &items);
        } else {
            self.timeline.scroll.stop();
            if before.is_none() {
                self.timeline.unsearched_at = self.timeline.list.logical_scroll_top();
            }
            self.timeline.list.reset(items.len());
            if now.is_none() {
                self.timeline.list.scroll_to(self.timeline.unsearched_at);
            }
        }
        self.timeline.items = items;
        self.timeline.inputs = Some(inputs);
    }

    /// Brings the row of the file being read into view, unless all of it is.
    pub(super) fn follow_reading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.selected_file.read(cx).key() else {
            return;
        };
        let files = self.worktree.state.read(cx).changed_files(&key.source);
        let Some(file) = index_in(&key.source, files, Some(key)) else {
            return;
        };
        let row = self.timeline.items.iter().position(|item| match item {
            Item::UncommittedFile(row) => key.source == Source::Uncommitted && row.stands_for(file),
            Item::CommitFile { sha, row, .. } => {
                key.source == Source::Commit(sha.clone()) && row.stands_for(file)
            }
            _ => false,
        });
        let Some(row) = row else {
            return;
        };
        let (list, scroll) = (&self.timeline.list, &self.timeline.scroll);
        let page = list.viewport_bounds();
        let height = theme::WindowTheme::density(window, cx)
            .row_height
            .to_pixels(window.rem_size());
        let from_top = match list.bounds_for_item(row) {
            Some(bounds) => bounds.top() - page.top(),
            // It's out of view, past rows that are nearly all this tall.
            None => {
                let top = list.logical_scroll_top();
                height * (row as f32 - top.item_ix as f32) - top.offset_in_item
            }
        };
        let page = page.size.height;
        if from_top >= Pixels::ZERO && from_top + height <= page {
            return;
        }
        let above = page * REVEALED;
        if cx.reduce_motion() || from_top.abs() > page * 2. {
            scroll.stop();
            list.scroll_to(ListOffset {
                item_ix: row.saturating_sub((above / height) as usize),
                offset_in_item: Pixels::ZERO,
            });
            cx.notify();
        } else {
            let at = list.scroll_px_offset_for_scrollbar().y;
            scroll.glide_to(at - (from_top - above), FOLLOW, window, cx);
        }
    }

    pub(super) fn timeline(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .size_full()
            .child(
                list(
                    self.timeline.list.clone(),
                    cx.processor(|this, index, window, cx| {
                        // The list lays each row out on its own, so it must ask for the
                        // width.
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .child(this.render_item(index, window, cx))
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

    /// The list asks only for the rows on screen.
    fn render_item(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.timeline.items.get(index).cloned() else {
            return div().into_any_element();
        };
        let changes = self.worktree.changes(cx);
        match item {
            Item::Stashed => self.stashed(&changes, cx),
            Item::Uncommitted => self.uncommitted(&changes, window, cx).into_any_element(),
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
            Item::Reverted(sha) => {
                file_line(TimelineLine::Dashed, self.reverted_line(&sha, cx)).into_any_element()
            }
            Item::Head => {
                let search = (changes.head.is_some()).then(|| self.search_button(cx));
                marker("HEAD", TimelineLine::Dashed, cx)
                    .children(search.map(|search| div().ml_auto().child(search)))
                    .into_any_element()
            }
            Item::Origin => {
                let remote = changes
                    .upstream
                    .as_ref()
                    .map(|upstream| upstream.remote.clone());
                marker(remote.unwrap_or_default(), TimelineLine::Solid, cx).into_any_element()
            }
            Item::Commit { sha, era, .. } => {
                match (changes.commit(&sha)).or_else(|| self.history()?.commit(&sha)) {
                    Some(commit) => self.commit_row(commit, era, index == 0, cx),
                    None => div().into_any_element(),
                }
            }
            Item::CommitFile { sha, era, row } => {
                let files = self.worktree.state.read(cx).commit_files(&sha).cloned();
                let files = files.unwrap_or_default();
                let source = Source::Commit(sha);
                file_line(
                    TimelineLine::Solid,
                    self.render_file_row(&source, &files, &row, cx),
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
            Item::ExpandToggle => self.expand_toggle(changes.cut_off, cx),
        }
    }

    fn uncommitted(
        &self,
        changes: &Changes,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let total = changes.uncommitted.len();
        let ring = StatusRing::new("stage-all", ring_fill(changes.staging()))
            .color(|colors| colors.diff_modified)
            .size(on_line(dp(14.), window));
        let ring = if total > 0 {
            ring.on_click(view_callback(cx, |this: &mut Self, _, cx| {
                this.toggle_all_staged(cx)
            }))
        } else {
            ring
        };
        let held = changes.is_held();
        let joining = changes.unfinished();
        let ring = div()
            .id("stage-all-held")
            .when_some(joining.filter(|_| held), |ring, joining| {
                ring.with_tooltip(text_tooltip(part_of(joining)))
            })
            .child(ring.locked(held));
        let ring = self
            .with_notice(Control::StageAll, ring, cx)
            .into_any_element();
        let colors = &cx.theme().colors;
        let density = cx.density();
        let open = self.uncommitted_open;
        let scope = self.worktree.scope();
        TimelineRow::new()
            .items_center()
            .h(density.row_height + dp(8.))
            .below(TimelineLine::Dashed)
            .node(TimelineNode::Mark(ring))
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
                    .hover(|label| label.bg(colors.surface_hover))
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
            .child(FileLayout::shown_in(scope, cx).switch(scope))
    }

    /// The line starts at the row's node when it's the `first`, as in a search.
    fn commit_row(
        &self,
        commit: &Commit,
        era: Era,
        first: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let density = cx.density().clone();
        let open = self.is_open(&commit.sha);
        let menu_open = self.commit_menu_on(&commit.sha);
        let hovered = menu_open || self.hovered.is_commit(&commit.sha);
        let sha = commit.sha.clone();
        let marks = self.title_marks(&commit.title, cx);
        let title = div()
            .id(sha.clone())
            .debug_selector(|| format!("commit:{}", commit.title))
            .flex()
            .gap_1p5()
            .ml_1()
            .px_1()
            .rounded(density.radius_md)
            .hover(|title| title.bg(colors.surface_hover))
            .when(menu_open, |title| title.bg(colors.surface_hover))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener({
                    let sha = sha.clone();
                    move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_commit_menu(sha.clone(), event.position, window, cx)
                    }
                }),
            )
            .on_click(cx.listener({
                let sha = sha.clone();
                move |this, _, _, cx| this.toggle_commit(sha.clone(), cx)
            }))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover_commit(sha.clone(), *hovered, cx)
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
                            .child(StyledText::new(commit.title.clone()).with_highlights(marks)),
                    )
                } else {
                    title
                        .items_center()
                        .h(density.row_height)
                        .child(
                            FadeText::new(
                                commit.title.clone(),
                                match hovered {
                                    true => |colors| colors.surface_hover,
                                    false => |colors| colors.surface_panel,
                                },
                            )
                            .highlights(marks),
                        )
                        .when(commit.description.is_some(), |title| {
                            title.child(description_chip(cx))
                        })
                        .child(div().flex_1())
                }
            })
            .children((!self.shows_reverting(&commit.sha, cx)).then(|| {
                div()
                    .flex_none()
                    .font_family(cx.theme().fonts.code.clone())
                    .typeset(density.small)
                    .line_height(density.body.line_height)
                    .text_color(colors.text_faint)
                    .child(short_sha(&commit.sha).to_owned())
            }));

        let row = TimelineRow::new().below(TimelineLine::Solid);
        let row = row.when(!first, |row| row.above(TimelineLine::Solid));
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
                    body.children(commit.description.as_deref().map(|description| {
                        div()
                            .ml_1()
                            .px_1()
                            .pb_1p5()
                            .typeset(density.small)
                            .text_color(colors.text_muted)
                            .child(unwrapped(description))
                    }))
                }),
        )
        .children(self.revert_result(&commit.sha, cx))
        .into_any_element()
    }
}

/// The rows from the newest work to the oldest. Origin sits where pushed work starts, a line under
/// a commit just amended, and one where each of the discarded files was.
fn timeline_items(changes: &Changes, inputs: &TimelineInputs) -> Vec<Item> {
    let (branch, discarded) = (inputs.branch.as_deref(), &inputs.discarded);
    let mut items = Vec::new();
    if let Some(found) = &inputs.found {
        let own: HashSet<_> = changes.commits.iter().map(|commit| &commit.sha).collect();
        for sha in &found.shas {
            let era = match own.contains(sha) {
                true => Era::Branch,
                false => unlisted_era(changes),
            };
            commit_items(sha, era, inputs, &mut items);
        }
        items.extend((!found.shas.is_empty()).then_some(Item::End));
        return items;
    }
    if let Some(branch) = branch
        && changes.stashes_on(branch).next().is_some()
    {
        items.push(Item::Stashed);
    }
    items.push(Item::Uncommitted);
    if inputs.uncommitted_open {
        let files = &changes.uncommitted;
        let rows = inputs.file_rows(Source::Uncommitted, files);
        let mut rows: Vec<_> = rows.into_iter().map(Item::UncommittedFile).collect();
        for discarded in discarded {
            // Before the file that came after them, or last once that one is gone too.
            let before = discarded.before.as_ref();
            let before = files.iter().position(|file| Some(&file.path) == before);
            let after = |row: &Item| match row {
                Item::UncommittedFile(row) => before.is_some_and(|file| row.stands_for(file)),
                _ => false,
            };
            let at = rows.iter().position(after).unwrap_or(rows.len());
            rows.insert(at, Item::Discarded(discarded.sha.clone()));
        }
        items.extend(rows);
    }
    items.extend(inputs.reverted.clone().map(Item::Reverted));
    items.push(Item::Head);
    // Git's next read leaves the base's merges out as well, so the folded list still fills.
    let listed = |commit: &&Commit| inputs.merges || !commit.merge;
    let mut origin_shown = changes.upstream.is_none();
    for commit in changes.commits.iter().filter(listed) {
        if commit.pushed && !origin_shown {
            items.push(Item::Origin);
            origin_shown = true;
        }
        commit_items(&commit.sha, Era::Branch, inputs, &mut items);
        let amended = inputs.amended.as_ref();
        if let Some(amended) = amended.filter(|amended| amended.commit == commit.sha) {
            items.push(Item::Amended(amended.replaced.clone()));
        }
    }
    let earlier: Vec<_> = changes.earlier.iter().filter(listed).collect();
    let (first, more) = earlier.split_at(EARLIER_FOLDED.min(earlier.len()));
    let fades = !more.is_empty() && inputs.history.is_none();
    for (index, commit) in first.iter().enumerate() {
        let era = if fades && index + 1 == first.len() {
            Era::Fading
        } else {
            Era::Earlier
        };
        commit_items(&commit.sha, era, inputs, &mut items);
    }
    // The button stays in one place, since Collapse would be out of reach under every commit.
    let toggle = (!more.is_empty() || changes.cut_off).then_some(Item::ExpandToggle);
    let Some(history) = &inputs.history else {
        // A fading commit or the button ends the line.
        items.push(toggle.unwrap_or(Item::End));
        return items;
    };
    items.extend(toggle);
    let unlisted = history.unlisted(changes).filter(listed);
    for commit in more.iter().copied().chain(unlisted) {
        commit_items(&commit.sha, unlisted_era(changes), inputs, &mut items);
    }
    items.push(Item::End);
    items
}

/// How the commits that aren't listed as the branch's own look. Without a base, the branch started
/// with its very first commit, so they're its own too.
fn unlisted_era(changes: &Changes) -> Era {
    match changes.base {
        Some(_) => Era::Earlier,
        None => Era::Branch,
    }
}

fn commit_items(sha: &SharedString, era: Era, inputs: &TimelineInputs, items: &mut Vec<Item>) {
    let open = inputs.open_commit.as_ref();
    let open = open.filter(|open| open.sha == *sha);
    items.push(Item::Commit {
        sha: sha.clone(),
        era,
        open: open.is_some(),
    });
    if let Some(open) = open {
        let files = open.files.as_deref().unwrap_or_default();
        items.extend(
            inputs
                .file_rows(Source::Commit(sha.clone()), files)
                .into_iter()
                .map(|row| Item::CommitFile {
                    sha: sha.clone(),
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
    UncommittedFile(Entry),
    /// Holds the sha of the discard's stash.
    Discarded(SharedString),
    /// The line under the commit with this sha, which an amend just made.
    Amended(SharedString),
    /// The line under the uncommitted files that a revert of the commit with this sha staged.
    Reverted(SharedString),
    /// The marker where committed work starts.
    Head,
    /// The marker where pushed work starts.
    Origin,
    Commit {
        sha: SharedString,
        era: Era,
        open: bool,
    },
    CommitFile {
        sha: SharedString,
        era: Era,
        row: Entry,
    },
    /// The space under the open commit's files.
    CommitFilesEnd {
        era: Era,
    },
    End,
    ExpandToggle,
}

pub(super) struct Timeline {
    list: ListState,
    scroll: SmoothScroll<ListState>,
    items: Vec<Item>,
    /// What `items` came from, to lay them out again only when it changes.
    inputs: Option<TimelineInputs>,
    measured_at: Option<RowMetrics>,
    /// Where it was scrolled to when a search took its place.
    unsearched_at: ListOffset,
    /// Brings the file being read into view.
    pub(super) follow: bool,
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
            unsearched_at: ListOffset::default(),
            follow: false,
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
    /// The commit whose opposite is staged.
    reverted: Option<SharedString>,
    merges: bool,
    layout: FileLayout,
    reading: Option<FileKey>,
    toggled: HashMap<Source, Toggled>,
    uncommitted_open: bool,
    /// Every commit, when the list is expanded.
    history: Option<Arc<History>>,
    /// What a search found, which takes the place of everything else.
    found: Option<Arc<Found>>,
    open_commit: Option<OpenCommit>,
}

struct OpenCommit {
    sha: SharedString,
    /// `None` when they couldn't be read.
    files: Option<Arc<[FileChange]>>,
}

impl PartialEq for OpenCommit {
    fn eq(&self, other: &Self) -> bool {
        // A commit's files never change once they're read.
        self.sha == other.sha && self.files.is_some() == other.files.is_some()
    }
}

impl PartialEq for TimelineInputs {
    fn eq(&self, other: &Self) -> bool {
        // Changes are replaced, never changed in place, while anything else holds them.
        Arc::ptr_eq(&self.changes, &other.changes)
            && self.branch == other.branch
            && self.discarded == other.discarded
            && self.amended == other.amended
            && self.reverted == other.reverted
            && self.merges == other.merges
            && self.layout == other.layout
            && self.reading == other.reading
            && self.toggled == other.toggled
            && self.uncommitted_open == other.uncommitted_open
            && self.history.as_ref().map(Arc::as_ptr) == other.history.as_ref().map(Arc::as_ptr)
            && self.found.as_ref().map(Arc::as_ptr) == other.found.as_ref().map(Arc::as_ptr)
            && self.open_commit == other.open_commit
    }
}

impl TimelineInputs {
    fn file_rows(&self, source: Source, files: &[FileChange]) -> Vec<Entry> {
        let reading = index_in(&source, files, self.reading.as_ref());
        let none = Toggled::new();
        let toggled = self.toggled.get(&source).unwrap_or(&none);
        let paths = files.iter().map(|file| file.path.as_path());
        outline::shown(&outline::entries(self.layout, paths), reading, toggled)
    }
}

fn file_line(line: TimelineLine, row: AnyElement) -> TimelineRow {
    TimelineRow::new()
        .line(line)
        .child(div().flex().flex_col().flex_1().min_w_0().child(row))
}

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
) -> TimelineRow {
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
mod tests;
