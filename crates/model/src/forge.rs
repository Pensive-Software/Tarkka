//! What Tarkka reads from a forge, a service such as GitHub that hosts repositories and their pull
//! requests, what it writes there, and the trait a backend for one implements.

use std::{fmt, path::PathBuf, time::SystemTime};

use anyhow::Result;
use gpui::SharedString;

use crate::{
    DiffLine, ForgeId, Merge, MergeMethod, MergePlan, NextPart, PullRequest, PullRequestPart,
    PullRequestSummary, ReviewComment, ReviewThread, StateChange, Verdict,
};

/// The most bytes to read of one image. The largest of 160 in real pull requests was 4.7 MB.
pub const LARGEST_IMAGE: u64 = 10 * 1024 * 1024;

/// A repository on a forge.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ForgeRepository {
    /// The remote it was found by, as [`crate::remote_key`] writes it, to fetch from.
    pub remote: String,
    /// Its path on the host, such as `zed-industries/zed`.
    pub path: String,
    /// What the address of an issue's page starts with, which its number ends. A pull request's
    /// number leads to its own page from there.
    pub issues: String,
}

/// Reads a forge and writes to it. Its calls block, so a model makes them through
/// [`crate::Backend`]. One fails with a [`ForgeProblem`] when it's for one of those reasons, and one
/// that writes can fail with a [`WriteProblem`] too.
///
/// What the person writes on a pull request is kept in their one unsent review of it, which only
/// they can see. The forge shares it with its own pages, so it can change without Tarkka.
pub trait ForgeBackend: Send + Sync + fmt::Debug {
    /// How to sign in to it. This is known without asking the forge.
    fn sign_in(&self) -> ForgeSignIn;
    /// The repository that `remotes` lead to, each as [`crate::remote_key`] writes it, or `None`
    /// when no forge this backend knows has one. Of several, it's the one the others are forks
    /// of, or else the first.
    fn find(&self, remotes: &[String]) -> Result<Option<ForgeRepository>>;
    /// The open pull requests from `after` on, or from the start, as many as the backend can read
    /// without a long wait. One updated while the parts are read moves to the first, so read that
    /// again after the last.
    fn open_pull_requests(
        &self,
        repository: &ForgeRepository,
        after: Option<&NextPart>,
    ) -> Result<PullRequestPart>;
    /// The pull request with that number, with every thread and remark.
    fn pull_request(&self, repository: &ForgeRepository, number: usize) -> Result<PullRequest>;
    /// The pull request that the commit with that full SHA came with, or `None` when the forge knows
    /// of none or doesn't have the commit. It has as much of it as [`PullRequest::stack`] would.
    fn came_with(
        &self,
        repository: &ForgeRepository,
        commit: &str,
    ) -> Result<Option<PullRequestSummary>>;

    /// Whether the forge has a picture of the person or team called `name`, going by what was already
    /// read. This never sends a request.
    fn has_picture(&self, name: &str) -> bool;
    /// Reads the picture of the person or team called `name`, as the bytes of an image file. The forge is
    /// asked for a picture 80 px wide, which is sharp in the largest avatar.
    fn picture(&self, name: &str) -> Result<Vec<u8>>;
    /// Reads an image that Markdown in `repository` shows, as the bytes of an image file. `source` is the
    /// address in the Markdown, which can be on anyone's server. That server must not learn that the
    /// person looked at the image, so only the forge itself is asked for it.
    fn image(&self, repository: &ForgeRepository, source: &str) -> Result<Vec<u8>>;

    /// How many lines from a change a comment can be, where the lines next to one are 1 from it.
    /// Only its first and its last line have to be that near, each to any change in the file. This
    /// is known without reading the forge.
    fn comment_reach(&self) -> usize;
    /// Adds a comment to their unsent review of `pull`, and starts one if there's none. Its lines
    /// are those of `commit`, so it fails with [`WriteProblem::NewerCommits`] once that isn't the
    /// newest, and with [`WriteProblem::NoPlace`] when they're out of [`Self::comment_reach`].
    /// Saving the same comment twice makes two of it.
    fn save_comment(
        &self,
        pull: &ForgeId,
        commit: &str,
        comment: &NewComment,
    ) -> Result<ReviewThread>;
    /// Changes what a comment of theirs says, whether it's sent or not.
    fn edit_comment(&self, comment: &ForgeId, text: &str) -> Result<ReviewComment>;
    /// Deletes a comment of theirs, or does nothing when it's gone already.
    fn delete_comment(&self, comment: &ForgeId) -> Result<()>;
    /// Replies in a thread of `pull`. It goes out at once, unless they have an unsent review, which
    /// it then waits in. With `in_review` it always waits in one, and starts it if there's none.
    fn reply(
        &self,
        pull: &ForgeId,
        thread: &ForgeId,
        text: &str,
        in_review: bool,
    ) -> Result<ReviewComment>;
    /// Resolves a thread, or reopens it.
    fn set_resolved(&self, thread: &ForgeId, resolved: bool) -> Result<()>;
    /// Whether it takes any verdict but [`Verdict::Commented`] on the person's own pull request. This
    /// is known without asking the forge, and so is [`Self::takes_empty`].
    fn takes_own_verdict(&self) -> bool;
    /// Whether it takes a review with `verdict` that says nothing and has no comments to go with it.
    fn takes_empty(&self, verdict: Verdict) -> bool;
    /// Sends a review of `pull` with every comment that waits for one. When none do, the review is
    /// of `commit`, the newest one they've seen. Sending the same review twice makes two of it.
    fn send_review(&self, pull: &ForgeId, commit: &str, review: &NewReview) -> Result<()>;
    /// Makes a change that's in [`PullRequest::can`].
    fn change_state(&self, pull: &ForgeId, change: StateChange) -> Result<()>;
    /// Merges a pull request with every open one under it in its stack, or none of them, and waits
    /// until that's done. Fails with [`WriteProblem::NewerCommits`] or [`WriteProblem::MergesOtherwise`]
    /// when that isn't what `plan` says. Asking again is safe, whether it's still merging or has
    /// merged. Gives the method it merged by, which is the earlier one's when it still was, or `None`
    /// when the forge doesn't say.
    fn merge(
        &self,
        repository: &ForgeRepository,
        plan: &MergePlan,
        merge: &Merge,
    ) -> Result<Option<MergeMethod>>;
    /// Adds what [`Self::merge`] would merge to the merge queue, which picks the method and the message,
    /// or none of it. It fails like that does too, and asking again is as safe.
    fn enqueue(&self, repository: &ForgeRepository, plan: &MergePlan) -> Result<()>;
}

/// A comment to save.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewComment {
    pub path: PathBuf,
    /// The first and the last, in the order the diff has them, or `None` for the whole file.
    pub lines: Option<(DiffLine, DiffLine)>,
    pub text: String,
}

/// A review to send, apart from its comments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewReview {
    /// Never [`Verdict::Dismissed`].
    pub verdict: Verdict,
    /// Markdown.
    pub text: String,
}

impl Default for NewReview {
    fn default() -> Self {
        Self {
            verdict: Verdict::Commented,
            text: String::new(),
        }
    }
}

/// Why a forge couldn't be read or written to, when the person can do something about it or has to
/// wait. Nothing was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForgeProblem {
    /// There's no token to read it with.
    NoToken { cli: ForgeCli },
    /// The forge doesn't take the token, such as one that expired or was revoked.
    Refused { token: TokenSource },
    /// The token can't see the repository. Forges answer the same when there's no such repository.
    Hidden {
        /// The name the person looking goes by on the forge.
        me: SharedString,
        token: TokenSource,
    },
    /// The forge takes no more requests until then from anything signed in with their account.
    RateLimited {
        until: SystemTime,
        /// `None` when the forge wouldn't say that either.
        me: Option<SharedString>,
    },
    /// The forge can't be reached.
    Offline,
}

/// Why a forge that can be read didn't take what was written. Nothing was, except perhaps when it's
/// [`Self::Unanswered`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteProblem {
    /// It was sent and nothing came back, so the forge may have it all the same. Read the pull
    /// request before trying again.
    Unanswered,
    /// The token may read the repository but not write to it.
    ReadOnly { token: TokenSource },
    /// No comment can go there: the line is too far from a change, or the pull request doesn't
    /// change the file.
    NoPlace,
    /// Commits were pushed after the one that the lines are of.
    NewerCommits,
    /// It would end up on another branch than the person was told, others would merge with it, or a
    /// merge queue was turned on or off.
    MergesOtherwise,
    /// The comment, thread or pull request was deleted.
    Gone,
}

/// Where a token came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenSource {
    /// The environment variable with that name, which Tarkka reads only when it starts.
    Variable(&'static str),
    /// The forge's own command line tool, which is asked again for each read.
    Cli,
}

/// How to sign in to a forge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForgeSignIn {
    /// The command of the forge's own command line tool for it.
    pub command: &'static str,
    /// Where to get that tool, such as `cli.github.com`.
    pub site: &'static str,
    /// The environment variable that can have a token instead.
    pub variable: &'static str,
}

/// Whether the forge's own command line tool is here to sign in with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForgeCli {
    Installed,
    /// It's too old to share its sign-in.
    Outdated {
        /// The first version that can, such as `2.17`.
        needs: &'static str,
        /// The command that updates it, or `None` when it isn't clear what installed it.
        update: Option<&'static str>,
    },
    Missing {
        /// The command that installs it, or `None` when this machine has no one command for that.
        install: Option<&'static str>,
    },
}

impl ForgeProblem {
    /// Whether asking the forge again at `now` can go another way.
    pub fn may_be_over(&self, now: SystemTime) -> bool {
        match self {
            Self::RateLimited { until, .. } => now >= *until,
            _ => true,
        }
    }
}

impl fmt::Display for ForgeProblem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoToken { .. } => f.write_str("There's no token to sign in with"),
            Self::Refused { token } => write!(f, "{token} has expired or was revoked"),
            Self::Hidden { me, .. } => {
                write!(f, "The repository doesn't exist, or {me} can't see it")
            }
            Self::RateLimited { .. } => {
                f.write_str("There were too many requests, so it takes no more for now")
            }
            Self::Offline => f.write_str("It can't be reached"),
        }
    }
}

impl fmt::Display for WriteProblem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unanswered => f.write_str("It didn't answer, so this may be saved or not"),
            Self::ReadOnly { token } => write!(f, "{token} can read but not write"),
            Self::NoPlace => f.write_str("It takes no comment that far from a change"),
            Self::NewerCommits => f.write_str("Commits were pushed since, so the lines moved"),
            Self::MergesOtherwise => {
                f.write_str("Its base, its stack or its merge queue changed since")
            }
            Self::Gone => f.write_str("It was deleted there"),
        }
    }
}

impl std::error::Error for WriteProblem {}

impl fmt::Display for TokenSource {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Variable(name) => write!(f, "The token in {name}"),
            Self::Cli => f.write_str("Your sign-in"),
        }
    }
}

impl std::error::Error for ForgeProblem {}
