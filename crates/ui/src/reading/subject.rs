//! What's being read, as the page's title and a prompt name it.

use model::{Source, short_sha};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Subject {
    PullRequest { number: usize, title: String },
    Commit { sha: String, title: String },
    Uncommitted,
}

impl Subject {
    pub fn title(&self) -> String {
        match self {
            Subject::PullRequest { number, title } => format!("#{number} {title}"),
            Subject::Commit { sha, title } => format!("{} {title}", short_sha(sha)),
            Subject::Uncommitted => "Uncommitted changes".into(),
        }
    }

    pub fn is_uncommitted(&self) -> bool {
        *self == Subject::Uncommitted
    }

    /// Where its files are from, unless that's a pull request.
    pub fn source(&self) -> Option<Source> {
        match self {
            Subject::PullRequest { .. } => None,
            Subject::Commit { sha, .. } => Some(Source::Commit(sha.clone().into())),
            Subject::Uncommitted => Some(Source::Uncommitted),
        }
    }

    /// Its number, if comments can be sent to it.
    pub fn number(&self) -> Option<usize> {
        match self {
            Subject::PullRequest { number, .. } => Some(*number),
            _ => None,
        }
    }

    /// As a prompt names it.
    pub fn in_prompt(&self) -> String {
        match self {
            Subject::PullRequest { number, title } => format!("pull request #{number}, {title}"),
            Subject::Commit { sha, title } => format!("commit {sha}, {title}"),
            Subject::Uncommitted => "the uncommitted changes".into(),
        }
    }
}
