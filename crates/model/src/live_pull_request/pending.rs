//! A comment that isn't sent: how it is here, how its forge has it, and what makes them the same.

use std::path::Path;

use anyhow::Error;
use gpui::Task;

use crate::{ForgeId, NewComment, ReviewComment, ReviewPlace, ReviewThread, UnsentComment};

/// Names a comment on one pull request until Tarkka quits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingId(pub(super) usize);

pub struct PendingComment {
    pub id: PendingId,
    /// How it is here.
    pub unsent: UnsentComment,
    /// The commit that its lines are of.
    pub commit: String,
    pub(super) there: Option<There>,
    /// What was sent without an answer, so the forge may have it. It's looked for before anything
    /// is sent again.
    pub(super) maybe: Option<NewComment>,
    pub(super) deleted: bool,
    pub(super) running: bool,
    /// Why the last try failed. It stays while another runs that nobody asked for.
    pub failed: Option<NotSaved>,
}

/// A thread's first comment as the forge has it.
pub(super) struct There {
    pub id: ForgeId,
    pub pending: bool,
    pub said: NewComment,
}

/// Why the forge doesn't have a comment as it is here.
pub struct NotSaved {
    pub error: Error,
    /// Whether it was being deleted.
    pub deleting: bool,
    /// Whether it may have worked all the same.
    pub unsure: bool,
    /// Tries again by itself.
    pub(super) again: Option<Task<()>>,
}

/// What to do next for the forge to have a comment as it is here.
pub(super) enum Step {
    Save,
    /// Changes its words to these.
    Edit(There),
    /// Deletes it, to save it on other lines, since a forge can't move one.
    Move(ForgeId),
    Delete(ForgeId),
    /// It's on old code, which has no lines to go on any more.
    Impossible,
}

impl PendingComment {
    /// Whether the forge has it as it is here.
    pub fn is_saved(&self) -> bool {
        self.maybe.is_none() && self.step().is_none()
    }

    /// Whether the forge is being asked to save it.
    pub fn is_being_saved(&self) -> bool {
        self.failed.is_none() && !self.is_saved()
    }

    pub(super) fn here(&self) -> NewComment {
        let here = said(&self.unsent.thread);
        // A reply is on whichever lines its thread is on.
        let lines = here.lines.filter(|_| self.unsent.answers.is_none());
        NewComment { lines, ..here }
    }

    pub(super) fn step(&self) -> Option<Step> {
        let here = self.here();
        let is_reply = self.unsent.answers.is_some();
        let outdated = matches!(self.unsent.thread.place, ReviewPlace::Outdated(_));
        match &self.there {
            None if self.deleted => None,
            None if outdated && !is_reply => Some(Step::Impossible),
            None => Some(Step::Save),
            Some(there) if self.deleted => Some(Step::Delete(there.id.clone())),
            Some(There { id, said, .. })
                if !(outdated || is_reply)
                    && (&here.path, here.lines) != (&said.path, said.lines) =>
            {
                Some(Step::Move(id.clone()))
            }
            Some(there) if here.text != there.said.text => Some(Step::Edit(There {
                id: there.id.clone(),
                pending: there.pending,
                said: NewComment {
                    text: here.text,
                    ..there.said.clone()
                },
            })),
            Some(_) => None,
        }
    }
}

impl There {
    pub fn of_reply(path: &Path, reply: &ReviewComment) -> Option<Self> {
        let on_forge = reply.on_forge.as_ref()?;
        Some(Self {
            id: on_forge.id.clone(),
            pending: on_forge.pending,
            said: NewComment {
                path: path.into(),
                lines: None,
                text: reply.text.trim().into(),
            },
        })
    }

    /// `None` for a thread that's only on this machine.
    pub fn of(thread: &ReviewThread) -> Option<Self> {
        let first = thread.comments.first()?.on_forge.as_ref()?;
        Some(Self {
            id: first.id.clone(),
            pending: first.pending,
            said: said(thread),
        })
    }
}

/// Gives no lines for one on old code.
fn said(thread: &ReviewThread) -> NewComment {
    let texts = thread.comments.iter().map(|comment| comment.text.trim());
    NewComment {
        path: thread.path.clone(),
        lines: match thread.place {
            ReviewPlace::Lines { first, last } => Some((first, last)),
            ReviewPlace::File | ReviewPlace::Outdated(_) => None,
        },
        text: texts.collect::<Vec<_>>().join("\n"),
    }
}
