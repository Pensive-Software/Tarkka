//! What's being read, as the page's title and a prompt name it.

use model::{Source, short_sha};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Subject {
    PullRequest {
        number: usize,
        title: String,
        /// What its files are read from, once that's known.
        source: Option<Source>,
    },
    Commit {
        sha: String,
        /// Empty until it's read.
        title: String,
    },
    Uncommitted,
}

impl Subject {
    pub fn title(&self) -> String {
        match self {
            Subject::PullRequest { number, title, .. } => format!("#{number} {title}"),
            Subject::Commit { sha, title } => format!("{} {title}", short_sha(sha)),
            Subject::Uncommitted => "Uncommitted changes".into(),
        }
    }

    pub fn is_uncommitted(&self) -> bool {
        *self == Subject::Uncommitted
    }

    pub fn source(&self) -> Option<Source> {
        match self {
            Subject::PullRequest { source, .. } => source.clone(),
            Subject::Commit { sha, .. } => Some(Source::Commit(sha.clone().into())),
            Subject::Uncommitted => Some(Source::Uncommitted),
        }
    }

    pub fn in_prompt(&self) -> String {
        match self {
            Subject::PullRequest { number, title, .. } => {
                format!("pull request #{number}, {title}")
            }
            Subject::Commit { sha, title } if title.is_empty() => format!("commit {sha}"),
            Subject::Commit { sha, title } => format!("commit {sha}, {title}"),
            Subject::Uncommitted => "the uncommitted changes".into(),
        }
    }
}
