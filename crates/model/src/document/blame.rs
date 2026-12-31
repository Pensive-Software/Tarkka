//! Which commit each committed line of the document is from, once that's asked for.

use std::sync::Arc;

use anyhow::Result;
use gpui::Context;
use text::SourceStamp;

use super::{Document, DocumentSide};
use crate::{Blame, Blamed, FileOrigin, Load};

/// Each side's, once asked for.
#[derive(Default)]
pub(super) struct DocumentBlame {
    base: Option<Asked>,
    new: Option<Asked>,
}

struct Asked {
    file: Blamed,
    /// The text whose lines `blame` counts.
    text: SourceStamp,
    blame: Load<Arc<Blame>>,
}

impl DocumentBlame {
    fn side(&mut self, side: DocumentSide) -> &mut Option<Asked> {
        match side {
            DocumentSide::Base => &mut self.base,
            DocumentSide::New => &mut self.new,
        }
    }
}

impl Document {
    /// Which commit each line of `side` is from. `None` until [`crate::Projects::read_blame`] asks,
    /// and for a side that isn't in a commit. On a commit's new side, the lines it didn't add have
    /// none, since the old side has theirs.
    pub fn blame(&self, side: DocumentSide) -> Option<&Load<Arc<Blame>>> {
        let asked = match side {
            DocumentSide::Base => &self.blame.base,
            DocumentSide::New => &self.blame.new,
        };
        let asked = asked.as_ref()?;
        (asked.text == self.side_stamp(side)).then_some(&asked.blame)
    }

    pub(crate) fn wants_blame(&self) -> bool {
        self.blame.base.is_some() || self.blame.new.is_some()
    }

    /// What to ask Git about `side`, unless it's been asked. What's known stays until the answer
    /// when only the commit is another, as after committing other files.
    pub(crate) fn ask_blame(&mut self, side: DocumentSide) -> Option<Blamed> {
        let file = self.blamed(side)?;
        let text = self.side_stamp(side);
        let asked = self.blame.side(side);
        let known = asked.take_if(|it| it.text == text && !matches!(it.blame, Load::Failed(_)));
        let same = known.as_ref().is_some_and(|it| it.file == file);
        *asked = Some(Asked {
            file: file.clone(),
            text,
            blame: known.map_or(Load::Loading, |it| it.blame),
        });
        (!same).then_some(file)
    }

    /// Takes the `answer` to what [`Self::ask_blame`] gave, unless it's been asked again since.
    pub(crate) fn answer_blame(
        &mut self,
        side: DocumentSide,
        file: &Blamed,
        answer: Result<Blame>,
        cx: &mut Context<Self>,
    ) {
        let text = self.side_text(side);
        // The rope counts an empty line after the last line ending.
        let after_last = text.line(text.len_lines() - 1).len_bytes() == 0;
        let lines = text.len_lines() - usize::from(after_last);
        let Some(asked) = self.blame.side(side).as_mut() else {
            return;
        };
        if asked.file != *file {
            return;
        }
        asked.blame = match answer {
            // A filter such as Git LFS keeps something else in Git than what's checked out.
            Ok(blame) if blame.line_count() != lines => {
                Load::Failed("Git keeps other lines for this file".into())
            }
            Ok(blame) => Load::Ready(Arc::new(blame)),
            Err(error) => Load::failed(&error),
        };
        cx.notify();
    }

    fn blamed(&self, side: DocumentSide) -> Option<Blamed> {
        let commit = |file: &super::SideFile| match &file.source.origin {
            FileOrigin::Commit(commit) => commit.clone(),
            FileOrigin::Worktree => None,
        };
        let (file, since) = match side {
            DocumentSide::Base => (&self.base_file, None),
            DocumentSide::New => (&self.new_file, commit(&self.base_file)),
        };
        Some(Blamed {
            commit: commit(file).filter(|_| file.present)?,
            path: file.source.path.clone(),
            since,
        })
    }

    fn side_stamp(&self, side: DocumentSide) -> SourceStamp {
        match side {
            DocumentSide::Base => self.base.snapshot.stamp().clone(),
            DocumentSide::New => self.text_stamp(),
        }
    }
}
