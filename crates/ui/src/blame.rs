//! What says who last changed each line, for the editor and for a page of changes: the setting, and
//! what the column has beside each line.

mod card;

use std::sync::Arc;

use components::{BlameMark, Changed, IconButton, IconName, MenuAction, Tone};
use gpui::{App, SharedString, actions};
use model::{Blame, DiffLine, Document, DocumentSide, LineCommit, Load, Projects, Source};
use settings::{Control, Scope, Setting, Settings};
use theme::dp;

pub(crate) use card::{BlameCard, OpenBlamed, hang_card};

use crate::{
    age::{age_or_now, recency},
    editor::{Mode, Row, rows},
    shortcut::shortcut,
};

actions!(blame, [ToggleBlame]);

pub(crate) static BLAME: Setting<bool> = Setting {
    key: "editor.blame",
    name: "Blame",
    description: "Shows who last changed each line and how long ago, before the line numbers",
    default: false,
    control: Control::Toggle,
};

pub(crate) fn shows_blame(scope: Scope, cx: &App) -> bool {
    BLAME.get_in(scope, cx)
}

/// Turns it on or off for every file, in `scope`'s own settings if they set it.
pub(crate) fn toggle_blame(scope: Scope, cx: &mut App) {
    let owner = (cx.default_global::<Settings>()).owner(scope, BLAME.key);
    BLAME.set_in(!shows_blame(scope, cx), owner, cx);
}

/// Turns it on and off. `failed` is whether blame of what's shown couldn't be read.
pub(crate) fn blame_button(scope: Scope, failed: bool, cx: &App) -> IconButton {
    let on = shows_blame(scope, cx);
    let (tooltip, outcome) = match on && failed {
        true => ("Couldn't read blame", Tone::Error),
        false => ("Blame", Tone::Neutral),
    };
    IconButton::new("blame", IconName::History)
        .size(dp(26.))
        .color(|colors| colors.text_faint)
        .tooltip(tooltip)
        .keys(shortcut(&ToggleBlame, cx))
        .on(on)
        .outcome(outcome)
        .on_click(move |_, cx| toggle_blame(scope, cx))
}

/// Turns it on and off from a right-click menu, in a group of its own. Picked, it calls
/// [`toggle_blame`].
pub(crate) fn blame_action(scope: Scope, cx: &App) -> MenuAction {
    let label = match shows_blame(scope, cx) {
        true => "Hide blame",
        false => "Show blame",
    };
    MenuAction::new(IconName::History, label)
        .divided()
        .keys(shortcut(&ToggleBlame, cx))
}

const SIDES: [DocumentSide; 2] = [DocumentSide::Base, DocumentSide::New];

pub(crate) fn blame_failed(document: &Document) -> bool {
    let failed = |side| matches!(document.blame(side), Some(Load::Failed(_)));
    SIDES.into_iter().any(failed)
}

/// The blame of a document's sides that [`beside`] goes by, to tell when it has to be worked out
/// again.
#[derive(Default)]
pub(crate) struct KnownBlame([Option<Arc<Blame>>; 2]);

impl KnownBlame {
    pub fn of(document: &Document) -> Self {
        Self(SIDES.map(|side| document.blame(side)?.ready().cloned()))
    }
}

impl PartialEq for KnownBlame {
    fn eq(&self, other: &Self) -> bool {
        let [this, other] = [self, other].map(|it| it.0.each_ref().map(|it| it.as_ref()));
        this.map(|it| it.map(Arc::as_ptr)) == other.map(|it| it.map(Arc::as_ptr))
    }
}

/// What the column has beside a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Beside {
    pub line: DiffLine,
    /// Which run it's in, counted from the top. Its lines are next to each other and from one
    /// commit.
    pub run: usize,
    pub starts: bool,
    pub ends: bool,
    pub banded: bool,
}

impl Beside {
    pub fn mark(&self, document: &Document, projects: &Projects) -> BlameMark {
        let changed = |commit: &LineCommit| Changed {
            by: commit.author.clone(),
            login: login(commit),
            age: age_or_now(projects.now(), commit.written),
            recency: recency(projects.now(), commit.written),
        };
        BlameMark::new(document.line_commit(self.line).map(changed))
            .edges(self.starts, self.ends)
            .banded(self.banded)
    }
}

fn login(commit: &LineCommit) -> Option<SharedString> {
    Some(commit.login()?.to_owned().into())
}

/// What's beside each of `shown`, some of the document's rows in `mode`. Empty until each line's
/// commit is known.
pub(crate) fn beside(document: &Document, shown: &[Row], mode: Mode) -> Vec<Option<Beside>> {
    let reading = |side| matches!(document.blame(side), Some(Load::Loading));
    if SIDES.into_iter().any(reading) {
        return Vec::new();
    }
    // Folds hide lines without moving the bands of the ones around them.
    let unfolded = match mode {
        Mode::Changes | Mode::File => Mode::File,
        Mode::Plain => Mode::Plain,
    };
    let count = document.line_count();
    let whole = rows(document.diff(), count, unfolded, &[], None, &[]);
    let commit = |line| document.line_commit(line).map(|it| &it.sha);
    let mut lines = whole.iter().filter_map(|row| counted(document, row));
    let mut banded = false;
    let mut from = None;
    let mut run = 0;
    let mut beside: Vec<Option<Beside>> = Vec::with_capacity(shown.len());
    for row in shown {
        let Some(line) = counted(document, row) else {
            beside.push(None);
            continue;
        };
        for passed in lines.by_ref() {
            let now = commit(passed);
            banded ^= from.is_some_and(|from| from != now);
            from = Some(now);
            if passed == line {
                break;
            }
        }
        let above = beside.last_mut().and_then(Option::as_mut);
        let above = above.filter(|above| commit(above.line) == commit(line));
        let starts = above.is_none();
        run += usize::from(starts);
        if let Some(above) = above {
            above.ends = false;
        }
        beside.push(Some(Beside {
            line,
            run,
            starts,
            ends: true,
            banded,
        }));
    }
    beside
}

/// `None` for a row that isn't one line of the file, and for the empty one after the last line's
/// ending, which Git doesn't count. Also for one of a commit's that blame has no commit for: now and
/// then it finds a line unchanged where the diff has it as added.
fn counted(document: &Document, row: &Row) -> Option<DiffLine> {
    let text = document.text();
    row.diff_line()
        .filter(|line| match *line {
            DiffLine::New(line) => text.line_to_byte(line) < text.len_bytes(),
            DiffLine::Old(_) => true,
        })
        .filter(|&line| {
            document.key().source == Source::Uncommitted || document.line_commit(line).is_some()
        })
}
