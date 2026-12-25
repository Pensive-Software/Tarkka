//! The conflicts in the editor's text, waiting for their answers or settled: giving a side its
//! answer or taking it back, stepping from one to the next, and keeping the cursor and edits off
//! the marker lines.

mod whole_file;

use std::ops::Range;

use components::Answer;
use gpui::{App, Context, EventEmitter, ListOffset, Pixels, Window, actions};
use model::{Conflict, ConflictSide, Rope, conflicts, stray_markers};

use self::whole_file::WholeFile;
use super::{
    Editor, Mode,
    given::{Given, Settled},
    pane_render::ACCEPTS_ONE,
    pane_view::Landing,
    rows::Row,
    side_lines::SIDES,
};

actions!(editor, [NextConflict, PreviousConflict]);

/// How many lines show above a conflict that's scrolled to, so it's seen in its place.
const LINES_ABOVE: usize = 4;

/// Which conflict to go to from the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictStep {
    Next,
    Previous,
}

/// A step ran out of conflicts in the file, so whoever shows the files can go on to another
/// conflicted one.
pub struct ConflictsPassed(pub ConflictStep);

impl EventEmitter<ConflictsPassed> for Editor {}

/// A side of the `conflict`th conflict from the top was given its answer, or had it taken back.
#[derive(Clone, Copy, Debug)]
pub struct ConflictAnswered {
    pub conflict: usize,
    pub side: ConflictSide,
    pub given: bool,
}

impl EventEmitter<ConflictAnswered> for Editor {}

/// An edit changed which of the conflicts have both their answers, or which sides one of those
/// accepted, as answering one does, or undoing that.
pub struct ConflictsSettled;

impl EventEmitter<ConflictsSettled> for Editor {}

/// A conflict as it shows, settled or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Framed {
    /// By its lines in [`Conflicts::unsettled`].
    pub(crate) conflict: Conflict,
    /// The lines of the text it covers, markers included until it's settled.
    pub(crate) lines: Range<usize>,
    /// Whether `lines` are the conflict's own, with its markers. Those of a file one side deleted
    /// are the whole file, which has none.
    pub(crate) in_text: bool,
    /// The lines that show as its result: the user's own text over `lines`, and once it's
    /// settled, `lines` too.
    pub(crate) result: Range<usize>,
    /// How many lines of the side accepted first show under those, while the other side waits.
    pub(crate) previewed: usize,
    /// Whether nothing is in the result yet and it shows an empty line, to type on.
    pub(crate) blank: bool,
    /// The lines of the text each accepted side left, ours then theirs, once it's settled.
    pub(crate) landed: Option<[Option<Range<usize>>; 2]>,
    /// Which of the answers given is its.
    given: Option<usize>,
}

impl Framed {
    /// How many lines the result shows.
    pub(crate) fn result_lines(&self) -> usize {
        self.result.len() + self.previewed + usize::from(self.blank)
    }

    /// How many lines of the user's own are over the conflict.
    pub(crate) fn own_lines(&self) -> usize {
        self.lines.start - self.result.start
    }
}

/// How a conflicted file's conflicts show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// As the text they are.
    Text,
    /// As their sides.
    Sides,
    /// As their sides, with a line to type on before they're settled: in the result, or inline over
    /// the conflict.
    TypedIn,
}

#[derive(Default)]
pub(crate) struct Conflicts {
    /// Whether Git has the file as conflicted, or is about to, after an answer was taken back.
    /// Marker lines in any other file are text of its own.
    conflicted: bool,
    /// The ones left to settle, whether or not they show as their sides.
    found: Vec<Conflict>,
    /// The lines with a marker that's in no whole conflict, which show as the text they are.
    strays: Vec<usize>,
    /// The conflicts left and the settled ones, from the top, while they show as their sides.
    framed: Vec<Framed>,
    /// The text as it would be with none of them settled.
    unsettled: Rope,
    /// From the top, as `framed` is.
    given: Vec<Given>,
    /// A file one side deleted, where it shows as one conflict in place of any in its text.
    whole: Option<WholeFile>,
    /// What the edit about to happen leaves of the conflict it replaces, and its place in `given`.
    arriving: Option<(usize, Given)>,
    /// The sides each accepted when [`ConflictsSettled`] last said that changed. None for one that
    /// waited.
    settled: Vec<Option<Vec<ConflictSide>>>,
    /// The revision of the text that edits have been followed to.
    followed: usize,
    /// Which of [`Self::stops`] the last step went to, until the cursor moves again.
    stepped_to: Option<usize>,
    /// Which of `framed`, and then of `strays`, is marked as the one being settled, where one is.
    current: Option<usize>,
}

impl Conflicts {
    pub(crate) fn conflicted(&self) -> bool {
        self.conflicted
    }

    /// Whether the file has conflicts to show, or ones settled that can still be taken back.
    pub(super) fn has_any(&self) -> bool {
        let whole = self.whole.as_ref().and_then(WholeFile::accepted);
        self.conflicted || !self.given.is_empty() || whole.is_some()
    }

    /// The file one side deleted, where it shows as one conflict.
    pub(super) fn whole(&self) -> Option<&WholeFile> {
        self.whole.as_ref()
    }

    /// Whether the answer to a file one side deleted is to delete it.
    pub(super) fn deletes_file(&self) -> bool {
        self.whole.as_ref().is_some_and(WholeFile::is_deleted)
    }

    /// Whether the text doesn't show, as in a file one side deleted until it's kept.
    pub(super) fn hides_text(&self) -> bool {
        self.whole.as_ref().is_some_and(|whole| !whole.is_kept())
    }

    /// Says whether Git has the file as conflicted, and returns whether that changed. Once it
    /// doesn't, there's nothing left to take back unless the answers are `kept`.
    fn set_conflicted(&mut self, conflicted: bool, kept: bool) -> bool {
        let changed = self.conflicted != conflicted;
        if changed && !conflicted && !kept {
            self.given.clear();
        }
        self.conflicted = conflicted;
        changed
    }

    /// Forgets where the last step went, as moving the cursor or editing does.
    pub(crate) fn forget_step(&mut self) {
        self.stepped_to = None;
    }

    /// The answers given so far, and the revision of the text they're for.
    pub(crate) fn given(&self) -> (usize, Vec<Given>) {
        (self.followed, self.given.clone())
    }

    /// Conflicts with the answers from [`Self::given`], which only fit the text as it was then.
    pub(crate) fn with_given((followed, given): (usize, Vec<Given>), revision: usize) -> Self {
        Self {
            given: if followed == revision {
                given
            } else {
                Vec::new()
            },
            followed: revision,
            ..Self::default()
        }
    }

    /// Finds the conflicts in `text` again, or forgets them without one, though not their answers.
    /// Only ones `shown` as their sides are framed.
    pub(crate) fn find(&mut self, text: Option<&Rope>, shown: Shown) {
        let conflicted = text.filter(|_| self.conflicted);
        self.found = conflicted.map(conflicts).unwrap_or_default();
        self.strays = conflicted.map(stray_markers).unwrap_or_default();
        self.framed = Vec::new();
        self.unsettled = text.cloned().unwrap_or_default();
        let Some(text) = text.filter(|_| shown != Shown::Text && self.has_any()) else {
            return;
        };
        if let Some(whole) = &self.whole {
            self.unsettled = whole.unsettled.clone();
            self.framed = vec![whole.framed(text)];
            return;
        }
        let found: Vec<_> = (self.found.iter())
            .map(|conflict| bytes(text, conflict.lines()))
            .collect();
        self.given.retain(|given| match given.now.settled {
            Some(_) => {
                let apart = |it: &Range<usize>| {
                    it.end <= given.now.bytes.start || given.now.bytes.end <= it.start
                };
                given.covers_lines(text) && found.iter().all(apart)
            }
            None => found.contains(&given.now.bytes),
        });
        self.given
            .sort_by_key(|given| (given.now.bytes.start, given.now.bytes.end));
        let mut spans: Vec<_> = (self.given.iter().enumerate())
            .filter(|(_, given)| given.now.settled.is_some())
            .map(|(nth, given)| (given.now.bytes.clone(), Some(nth)))
            .collect();
        spans.extend(found.into_iter().map(|bytes| {
            let given = self.given.iter().position(|it| it.now.bytes == bytes);
            (bytes, given)
        }));
        spans.sort_by_key(|(bytes, _)| (bytes.start, bytes.end));

        for (bytes, given) in spans.iter().rev() {
            let Some(given) = given.map(|nth| &self.given[nth]) else {
                continue;
            };
            let chars =
                |bytes: Range<usize>| text.byte_to_char(bytes.start)..text.byte_to_char(bytes.end);
            if let Some(settled) = &given.now.settled {
                let covered = chars(bytes.clone());
                self.unsettled.remove(covered.clone());
                self.unsettled.insert(covered.start, &settled.original);
            }
            let own = text.line_to_byte(given.first_line(text));
            self.unsettled.remove(chars(own..bytes.start));
        }
        let lines = |bytes: &Range<usize>| {
            let end = text.byte_to_line(bytes.end);
            // A last line without a line break is covered whole.
            let partly = text.line_to_byte(end) < bytes.end;
            text.byte_to_line(bytes.start)..end + usize::from(partly)
        };
        let unsettled = if self.unsettled == *text {
            self.found.clone()
        } else {
            conflicts(&self.unsettled)
        };
        self.framed = unsettled
            .into_iter()
            .zip(spans)
            .map(|(conflict, (bytes, given))| {
                let answers = given.map(|nth| &self.given[nth]);
                let settled = answers.filter(|given| given.now.settled.is_some());
                let lines_of = lines(&bytes);
                let first = answers.map_or(lines_of.start, |given| given.first_line(text));
                let end = settled.map_or(lines_of.start, |_| lines_of.end);
                let accepted = answers.and_then(|given| given.accepted().next());
                let previewed = accepted.filter(|_| settled.is_none());
                Framed {
                    previewed: previewed.map_or(0, |side| conflict.side(side).len()),
                    blank: shown == Shown::TypedIn
                        && settled.is_none()
                        && accepted.is_none()
                        && first == end,
                    conflict,
                    result: first..end,
                    lines: lines_of,
                    in_text: true,
                    landed: settled
                        .map(|given| SIDES.map(|side| given.landed(side).as_ref().map(lines))),
                    given,
                }
            })
            .collect();
    }

    /// Follows an edit that put `new` where `old` was and left the text at `revision`, so each
    /// answer stays with its conflict. An edit that changes what was answered for forgets it. An
    /// edit already followed is left out.
    pub(crate) fn follow(&mut self, edits: &[(Range<usize>, Range<usize>)], revision: usize) {
        if revision <= self.followed {
            return;
        }
        self.followed = revision;
        let arriving = self.arriving.take();
        for (old, new) in edits {
            let mut nth = 0;
            // Whether it's an edit to one above, which the rest only move with.
            let mut above = false;
            self.given.retain_mut(|given| {
                above |= arriving.as_ref().is_some_and(|(at, _)| *at <= nth);
                nth += 1;
                let took = arriving.is_none() && !above && given.undo_or_redo(old, new);
                let stays = took || given.follow(old, new, above);
                above |= took;
                stays
            });
        }
        if let Some((at, given)) = arriving {
            self.given.insert(at.min(self.given.len()), given);
        }
        // Undoing what settled a conflict brings it back, whatever Git has the file as by then.
        self.conflicted |= self.given.iter().any(|given| given.now.settled.is_none());
    }

    /// The conflicts left to settle.
    pub(crate) fn all(&self) -> &[Conflict] {
        &self.found
    }

    /// The lines each step goes to: the conflicts left to settle, or once there are none, the
    /// markers left behind.
    fn stops(&self) -> Vec<Range<usize>> {
        match self.found.is_empty() {
            true => self.strays.iter().map(|line| *line..line + 1).collect(),
            false => self.found.iter().map(Conflict::lines).collect(),
        }
    }

    /// Every conflict that shows, the settled ones too.
    pub(crate) fn framed(&self) -> &[Framed] {
        &self.framed
    }

    /// Which of those that show, and then of the markers left behind, is marked as the one being
    /// settled.
    pub(crate) fn current(&self) -> Option<usize> {
        let last = (self.framed.len() + self.strays.len()).checked_sub(1)?;
        self.current.map(|current| current.min(last))
    }

    /// The line of the `nth` one [`Self::current`] counts, when that's a marker left behind.
    fn stray_at(&self, nth: usize) -> Option<usize> {
        self.strays
            .get(nth.checked_sub(self.framed.len())?)
            .copied()
    }

    /// The line of the marker left behind that's marked as the one to settle.
    pub(super) fn current_stray(&self) -> Option<usize> {
        self.stray_at(self.current()?)
    }

    /// Whether `line` has a marker that's in no whole conflict.
    pub(super) fn is_stray(&self, line: usize) -> bool {
        self.strays.binary_search(&line).is_ok()
    }

    /// The text as it would be with no conflict settled, whose lines [`Framed::conflict`] counts.
    pub(crate) fn unsettled(&self) -> &Rope {
        &self.unsettled
    }

    /// Which of those that show is the `nth` left to settle.
    pub(super) fn framed_at(&self, nth: usize) -> Option<usize> {
        let mut waiting = (0..self.framed.len()).filter(|&at| self.framed[at].landed.is_none());
        waiting.nth(nth)
    }

    /// The answer `side` of the `conflict`th that shows has.
    pub(crate) fn answer(&self, conflict: usize, side: ConflictSide) -> Option<Answer> {
        let framed = self.framed.get(conflict)?;
        if let Some(whole) = &self.whole {
            return whole.answer(side);
        }
        self.given[framed.given?].answer(side)
    }

    /// The sides of the `conflict`th that shows that were accepted, in the order they were.
    pub(crate) fn accepted(&self, conflict: usize) -> impl Iterator<Item = ConflictSide> {
        let given = self.framed.get(conflict).and_then(|it| it.given);
        let accepted = given.into_iter().flat_map(|nth| self.given[nth].accepted());
        accepted.chain(self.whole.as_ref().and_then(WholeFile::accepted))
    }

    /// How the `conflict`th that shows came out: accepted when either side went into the result,
    /// and dismissed when nothing did, as in a file that's deleted.
    /// None until it's settled.
    pub(crate) fn outcome(&self, conflict: usize) -> Option<Answer> {
        self.framed.get(conflict)?.landed.as_ref()?;
        let taken = self.accepted(conflict).next().is_some();
        Some(if taken && !self.deletes_file() {
            Answer::Accepted
        } else {
            Answer::Dismissed
        })
    }

    /// Whether `side` of the `conflict`th that shows was dismissed.
    pub(crate) fn dismissed(&self, conflict: usize, side: ConflictSide) -> bool {
        self.answer(conflict, side) == Some(Answer::Dismissed)
    }

    /// The conflict left to settle that `line` is in, on a marker line or a side's.
    fn at(&self, line: usize) -> Option<&Conflict> {
        let after = self
            .found
            .partition_point(|conflict| conflict.lines().end <= line);
        let conflict = self.found.get(after)?;
        conflict.lines().contains(&line).then_some(conflict)
    }

    /// Whether `line` is in a conflict left to settle.
    pub(crate) fn holds(&self, line: usize) -> bool {
        self.hides_text() || self.at(line).is_some()
    }

    /// Whether `line` is one of a conflict's marker lines, which a label stands in for.
    pub(crate) fn is_marker(&self, line: usize) -> bool {
        self.at(line)
            .is_some_and(|conflict| conflict.side_of(line).is_none())
    }

    /// Gives `side` of the `conflict`th that shows its `answer`, or takes back the one it has. The
    /// conflict is settled while both sides have theirs, which with `one` accepting a side is enough
    /// for, as [`Given::give`] says. Returns the edit that takes: the bytes to replace, and either
    /// the accepted sides in the order they were answered, or the conflict as Git left it. None
    /// while it only waits.
    pub(crate) fn give(
        &mut self,
        conflict: usize,
        (side, answer): (ConflictSide, Option<Answer>),
        one: bool,
        text: &Rope,
    ) -> Option<(Range<usize>, String)> {
        let slot = self.slot(conflict, text)?;
        let framed = &self.framed[conflict];
        let covers = bytes(text, framed.lines.clone());
        let was = &self.given[slot];
        let mut given = was.clone();
        given.give(side, answer, one);
        let settles = given.now.answers.len() == SIDES.len();
        let with = match given.now.settled.take() {
            Some(settled) if !settles => settled.original,
            None if !settles => {
                self.given[slot] = given;
                return None;
            }
            settled => {
                // One that's in the text already stays as it was edited there.
                let lines = |side| match was.landed(side) {
                    Some(landed) => text.byte_slice(landed).to_string(),
                    None => {
                        let lines = bytes(&self.unsettled, framed.conflict.side(side));
                        self.unsettled.byte_slice(lines).to_string()
                    }
                };
                let mut with = String::new();
                let mut second = covers.start;
                for (nth, (side, answer)) in given.now.answers.iter().enumerate() {
                    if nth == 1 {
                        if !with.is_empty() && !with.ends_with('\n') {
                            with.push('\n');
                        }
                        second += with.len();
                    }
                    if *answer == Answer::Accepted {
                        with += &lines(*side);
                    }
                }
                let original = settled.map(|settled| settled.original);
                given.now.settled = Some(Settled {
                    original: original
                        .unwrap_or_else(|| text.byte_slice(covers.clone()).to_string()),
                    second,
                });
                with
            }
        };
        if covers.is_empty() && with.is_empty() {
            self.given[slot] = given;
            return None;
        }
        given.changed(was.now.clone(), covers.start..covers.start + with.len());
        self.given.remove(slot);
        self.conflicted |= given.now.settled.is_none();
        self.arriving = Some((slot, given));
        Some((covers, with))
    }

    /// Where what's kept of the `conflict`th that shows is in `given`, put there with no answers
    /// when nothing was.
    pub(super) fn slot(&mut self, conflict: usize, text: &Rope) -> Option<usize> {
        let framed = self.framed.get(conflict)?;
        if framed.given.is_some() {
            return framed.given;
        }
        let covers = bytes(text, framed.lines.clone());
        let above = &self.framed[..conflict];
        let slot = above.iter().filter(|it| it.given.is_some()).count();
        self.given.insert(slot, Given::new(covers));
        self.framed[conflict].given = Some(slot);
        let below = self.framed[conflict + 1..].iter_mut();
        below
            .filter_map(|it| it.given.as_mut())
            .for_each(|given| *given += 1);
        Some(slot)
    }
}

impl Editor {
    /// Says whether Git has the document's file as conflicted, which shows the conflicts in its
    /// text as their sides.
    pub fn set_conflicted(&mut self, conflicted: bool, cx: &mut Context<Self>) {
        let kept = self.on_conflict_screen;
        if self.conflicts.set_conflicted(conflicted, kept) {
            self.follow_settled_file(cx);
            self.update_rows(cx);
        }
    }

    /// Finds a conflicted file's conflicts in the text as it is now. They show as their sides in
    /// the three panes whatever the mode, and inline outside Plain mode.
    pub(super) fn find_conflicts(&mut self, cx: &App) {
        let whole = self.conflicts.whole().is_some();
        let inline = self.mode != Mode::Plain && (self.editable(cx) || whole);
        let shown = match self.wants_panes(cx) || inline {
            true if self.on_conflict_screen => Shown::TypedIn,
            true => Shown::Sides,
            false => Shown::Text,
        };
        self.conflicts.find(self.text(cx), shown);
    }

    /// Follows an edit's `changes`, which left the text at `revision`.
    pub(super) fn follow_edit(
        &mut self,
        changes: &[(Range<usize>, Range<usize>)],
        revision: usize,
        cx: &mut Context<Self>,
    ) {
        self.conflicts.follow(changes, revision);
        // A search leaves out what a conflict hides, as the text now has it.
        self.find_conflicts(cx);
        self.say_settled(cx);
    }

    fn say_settled(&mut self, cx: &mut Context<Self>) {
        let framed = self.conflicts.framed().iter().enumerate();
        let settled = framed.map(|(conflict, framed)| {
            let landed = framed.landed.as_ref();
            landed.map(|_| self.conflicts.accepted(conflict).collect())
        });
        let settled: Vec<_> = settled.collect();
        if settled != self.conflicts.settled {
            self.conflicts.settled = settled;
            cx.emit(ConflictsSettled);
        }
    }

    /// Shows a file one side deleted as one conflict over all of it, or stops when neither did.
    pub(super) fn find_whole_file(&mut self, cx: &App) {
        let deleted = self.panes.deleted_side(cx);
        let kept = deleted.and_then(|deleted| {
            let kept = WholeFile::taken(deleted, Answer::Dismissed);
            Some((deleted, self.panes.side_text(kept, cx)?))
        });
        self.conflicts.whole = kept
            .filter(|_| self.on_conflict_screen)
            .map(|(deleted, kept)| WholeFile::new(deleted, kept));
        self.follow_settled_file(cx);
    }

    /// Takes the answer to a file one side deleted from whether it's there, for one that was
    /// settled before this showed it or outside Tarkka.
    fn follow_settled_file(&mut self, cx: &App) {
        let present = self.editable(cx);
        let settled = !self.conflicts.conflicted;
        if let Some(whole) = self.conflicts.whole.as_mut().filter(|_| settled) {
            whole.settled_with(present);
        }
    }

    /// Whether the answer to a file one side deleted is to delete it.
    pub fn deletes_file(&self) -> bool {
        self.conflicts.deletes_file()
    }

    /// Whether the answer to a file one side deleted is to keep it, though it's gone from the disk.
    pub fn keeps_missing_file(&self, cx: &App) -> bool {
        self.conflicts.whole().is_some_and(WholeFile::is_kept) && !self.editable(cx)
    }

    /// Keeps or deletes a file one side deleted, or takes that answer back. The text stays as it
    /// is, so only the rows change.
    fn answer_whole_file(&mut self, accepted: Option<ConflictSide>, cx: &mut Context<Self>) {
        if let Some(whole) = &mut self.conflicts.whole {
            whole.accept(accepted);
            // Git is about to have it as conflicted again.
            self.conflicts.conflicted |= accepted.is_none();
            self.update_rows(cx);
            self.say_settled(cx);
        }
    }

    /// How many conflicts the conflicted file has left to settle.
    pub fn conflict_count(&self) -> usize {
        self.conflicts.all().len()
    }

    /// How many markers the conflicted file has that are in no whole conflict.
    pub fn stray_marker_count(&self) -> usize {
        self.conflicts.strays.len()
    }

    /// Moves the cursor into the conflict after it, or the one before it, or once they're all
    /// settled, to a marker left behind. With none that way in the file, says so with
    /// [`ConflictsPassed`].
    pub fn step_conflict(&mut self, step: ConflictStep, cx: &mut Context<Self>) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let line = text.byte_to_line(self.selection.cursor());
        let stops = self.conflicts.stops();
        let to = match (
            self.conflicts.stepped_to.filter(|at| *at < stops.len()),
            step,
        ) {
            // The cursor is still where the last step left it, which in the three panes is past
            // the conflict and not in it.
            (Some(at), ConflictStep::Next) => (at + 1 < stops.len()).then_some(at + 1),
            (Some(at), ConflictStep::Previous) => at.checked_sub(1),
            (None, ConflictStep::Next) => stops.iter().position(|it| it.start > line),
            (None, ConflictStep::Previous) => stops.iter().rposition(|it| it.end <= line),
        };
        match to {
            Some(stop) => self.enter_stop(stop, cx),
            None => cx.emit(ConflictsPassed(step)),
        }
    }

    /// Moves the cursor to the first place a step goes to, or the last when stepping back, as
    /// arriving from another file does.
    pub fn enter_conflicts(&mut self, step: ConflictStep, cx: &mut Context<Self>) {
        let stop = match step {
            ConflictStep::Next => 0,
            ConflictStep::Previous => self.conflicts.stops().len().saturating_sub(1),
        };
        self.enter_stop(stop, cx);
    }

    /// Puts the cursor on the first line that shows from the start of the `nth` of the
    /// [`Conflicts::stops`], with a conflict's top in view.
    fn enter_stop(&mut self, nth: usize, cx: &mut Context<Self>) {
        let stops = self.conflicts.stops();
        let (Some(text), Some(stop)) = (self.text(cx), stops.get(nth)) else {
            return;
        };
        let start = text.line_to_byte(stop.start);
        self.selection.move_cursor(start, false);
        self.goal = None;
        self.cursor_moved(cx);
        self.conflicts.stepped_to = Some(nth);
        let conflict = self.conflicts.framed_at(nth);
        self.mark_conflict(conflict);
        let top = |row: &Row| match row {
            Row::SideLabel { conflict: of, side } => {
                Some(*of) == conflict && *side == ConflictSide::Ours
            }
            Row::Bar { conflict: of } => Some(*of) == conflict,
            _ => false,
        };
        if let Some(row) = self.rows.iter().position(top) {
            self.list.scroll_to_reveal_item(row);
        }
    }

    pub(super) fn next_conflict(
        &mut self,
        _: &NextConflict,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_conflict(ConflictStep::Next, cx);
    }

    pub(super) fn previous_conflict(
        &mut self,
        _: &PreviousConflict,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_conflict(ConflictStep::Previous, cx);
    }

    /// Whether `line` of the text doesn't show as a line the cursor can sit on: every line of a
    /// conflict in the three panes, where the sides show them, and outside Plain mode a marker
    /// line, which a label stands in for. An empty result's line to type on does show, in place of
    /// the first of the conflict's.
    pub(super) fn hides(&self, line: usize, cx: &App) -> bool {
        if self.wants_panes(cx) {
            self.conflicts.holds(line) && self.conflicts.blank_on(line).is_none()
        } else {
            self.mode != Mode::Plain
                && self.conflicts.is_marker(line)
                && self.conflicts.blank_on(line).is_none()
        }
    }

    /// Moves the cursor off a line of a conflict that doesn't show as text. From the line's
    /// start, where stepping right gets to, it goes on to the next line that shows, and from
    /// anywhere else back to the end of the one before.
    pub(super) fn leave_markers(&mut self, cx: &App) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let cursor = self.selection.cursor();
        let line = text.byte_to_line(cursor);
        let start = text.line_to_byte(line);
        let to = if self.conflicts.blank_on(line).is_some() && cursor != start {
            Some(start)
        } else if self.hides(line, cx) {
            let shows = |line: &usize| !self.hides(*line, cx);
            let after = (line + 1..text.len_lines())
                .find(shows)
                .map(|line| text.line_to_byte(line));
            let before = (0..line).rev().find(shows).map(|line| {
                let (start, line) = self.shown_line(text, line);
                start + line.len()
            });
            match cursor == start {
                true => after.or(before),
                false => before.or(after),
            }
        } else {
            None
        };
        if let Some(to) = to {
            let selecting = !self.selection.range.is_empty();
            self.selection.move_cursor(to, selecting);
        }
    }

    /// Whether an edit of `range` would start or end on a line of a conflict that doesn't show as
    /// text, so nothing typed or deleted reaches into one.
    pub(super) fn reaches_marker(&self, range: &Range<usize>, cx: &App) -> bool {
        self.text(cx).is_some_and(|text| {
            [range.start, range.end].into_iter().any(|offset| {
                let line = text.byte_to_line(offset);
                let past = || offset > text.line_to_byte(line);
                self.hides(line, cx) || (self.conflicts.blank_on(line).is_some() && past())
            })
        })
    }

    /// Whether each conflict of the file has both its answers, from the top. Empty for a file with
    /// none to answer.
    pub fn answered_conflicts(&self) -> Vec<bool> {
        let framed = self.conflicts.framed().iter();
        framed.map(|framed| framed.landed.is_some()).collect()
    }

    /// Whether `side` of the `conflict`th conflict from the top has its answer.
    pub fn has_answer(&self, conflict: usize, side: ConflictSide) -> bool {
        self.conflicts.answer(conflict, side).is_some()
    }

    /// Which conflict is marked as the one being settled, by where it is from the top, once
    /// [`Self::show_conflict`] has marked one. Markers left behind count on from the conflicts.
    pub fn current_conflict(&self) -> Option<usize> {
        self.conflicts.current()
    }

    /// Marks the `nth` conflict from the top as the one being settled, as [`Self::current_conflict`]
    /// counts them, and scrolls to it unless all of it is in view.
    pub fn show_conflict(&mut self, nth: usize, cx: &mut Context<Self>) {
        self.conflicts.current = Some(nth);
        let stray = self.conflicts.stray_at(nth);
        let shows = |row: &Row| match row {
            Row::SideLabel { conflict, .. } | Row::ConflictEnd { conflict, .. } => *conflict == nth,
            row => stray.is_some() && row.text_line() == stray,
        };
        let inline = || {
            let first = self.rows.iter().position(shows)?;
            Some(first..self.rows.iter().rposition(shows)? + 1)
        };
        let rows = self.panes.bands().get(nth).cloned().or_else(inline);
        if let Some(rows) = rows.filter(|rows| !self.in_view(rows)) {
            self.scroll.stop();
            self.list.scroll_to(ListOffset {
                item_ix: rows.start.saturating_sub(LINES_ABOVE),
                offset_in_item: Pixels::ZERO,
            });
        }
        cx.notify();
    }

    /// Whether the list last drew all of `rows` clear of what's over its bottom.
    fn in_view(&self, rows: &Range<usize>) -> bool {
        let view = self.list.viewport_bounds();
        let bounds = |row| self.list.bounds_for_item(row);
        bounds(rows.start)
            .zip(bounds(rows.end - 1))
            .is_some_and(|(first, last)| {
                first.top() >= view.top() && last.bottom() <= view.bottom()
            })
    }

    /// Moves the mark to the `conflict`th that shows, where one is marked.
    pub(super) fn mark_conflict(&mut self, conflict: Option<usize>) {
        if self.conflicts.current.is_some() {
            self.conflicts.current = conflict.or(self.conflicts.current);
        }
    }

    /// Gives a side of the `conflict`th conflict that shows its answer, or takes back the one it
    /// has, with what [`ACCEPTS_ONE`] adds. Settling a conflict, and bringing a settled one back,
    /// is one undo step.
    pub(crate) fn answer(
        &mut self,
        conflict: usize,
        side: ConflictSide,
        answer: Option<Answer>,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.document.clone() else {
            return;
        };
        self.mark_conflict(Some(conflict));
        let whole = self.conflicts.whole().is_some();
        // Dismissing one side of a whole file is accepting the other.
        let (side, answer) = match answer.filter(|_| whole) {
            Some(answer) => (WholeFile::taken(side, answer), Some(Answer::Accepted)),
            None => (side, answer),
        };
        // An accepted side's lines land after the other's, when those were accepted first.
        let first = self.conflicts.accepted(conflict).find(|it| *it != side);
        let framed = self.conflicts.framed().get(conflict);
        let rows = framed.and_then(|framed| {
            let count = |side| framed.conflict.side(side).len();
            let above = match &framed.landed {
                Some(landed) => landed.iter().flatten().map(Range::len).sum(),
                None => first.map_or(0, count),
            };
            let above = framed.own_lines() + above;
            // Nothing crosses otherwise, but the result closes over what leaves it.
            let closes = self.panes.closes && (answer.is_none() || framed.blank);
            match answer {
                Some(Answer::Accepted) => Some(above..above + count(side)),
                _ => closes.then_some(0..0),
            }
        });
        let landing = rows.map(|rows| Landing { conflict, rows });
        let edit = if whole {
            self.answer_whole_file(answer.map(|_| side), cx);
            None
        } else {
            let text = document.read(cx).text();
            let one = ACCEPTS_ONE.get_in(self.scope, cx);
            self.conflicts.give(conflict, (side, answer), one, text)
        };
        match edit {
            Some((range, with)) => {
                document.update(cx, |document, _| document.break_undo_group());
                self.edit(range, &with, cx);
                document.update(cx, |document, _| document.break_undo_group());
            }
            None => {
                if answer.is_none() {
                    self.panes.stop_sliding();
                }
                self.update_rows(cx);
            }
        }
        if let Some(landing) = landing {
            self.slide(side, landing, cx);
        }
        cx.emit(ConflictAnswered {
            conflict,
            side,
            given: answer.is_some(),
        });
    }
}

/// The bytes of whole `lines`, line endings included.
fn bytes(text: &Rope, lines: Range<usize>) -> Range<usize> {
    text.line_to_byte(lines.start)..text.line_to_byte(lines.end)
}

#[cfg(test)]
pub(crate) mod tests;
