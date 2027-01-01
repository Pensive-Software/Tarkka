//! Reads pull requests from GitHub's GraphQL API and writes on them, with a token from the
//! environment or from GitHub's own command line tool. Only github.com, not a company's own GitHub
//! server.
//!
//! A type whose name ends in `Answer` is a piece of GitHub's JSON, with only the fields a query asks
//! for, and optional where GitHub's schema says they may be null. What the app works with is in
//! `model`.

mod api;
mod came_with;
mod checks;
mod cli;
mod downloads;
mod find;
mod full;
mod images;
mod list;
mod merge;
mod merge_queue;
mod mergeable;
mod pages;
mod pictures;
mod programs;
mod pull;
mod ssh;
#[cfg(test)]
mod test_support;
mod token;
mod write;

use anyhow::Result;
use model::{
    ForgeBackend, ForgeId, ForgeRepository, ForgeSignIn, Merge, MergeMethod, MergePlan, NewComment,
    NewReview, NextPart, PullRequest, PullRequestPart, PullRequestSummary, ReviewComment,
    ReviewThread, StateChange, Verdict,
};

#[derive(Debug)]
pub struct GitHub {
    api: api::Api,
    ssh: ssh::Ssh,
}

impl GitHub {
    /// Reads the token variables and the `PATH` once, here.
    pub fn from_env() -> Self {
        let programs = programs::Programs::from_env();
        let tokens = token::Tokens::from_env(programs.clone());
        Self {
            api: api::Api::new(tokens, api::Http::default()),
            ssh: ssh::Ssh::new(programs),
        }
    }
}

impl ForgeBackend for GitHub {
    fn sign_in(&self) -> ForgeSignIn {
        token::SIGN_IN
    }

    /// Only asks GitHub when several of `remotes` are on it, so one is found without a token.
    fn find(&self, remotes: &[String]) -> Result<Option<ForgeRepository>> {
        find::find(&self.api, &self.ssh, remotes)
    }

    fn open_pull_requests(
        &self,
        repository: &ForgeRepository,
        after: Option<&NextPart>,
    ) -> Result<PullRequestPart> {
        list::open(&self.api, repository, after)
    }

    fn pull_request(&self, repository: &ForgeRepository, number: usize) -> Result<PullRequest> {
        full::read(&self.api, repository, number)
    }

    fn came_with(
        &self,
        repository: &ForgeRepository,
        commit: &str,
    ) -> Result<Option<PullRequestSummary>> {
        came_with::read(&self.api, repository, commit)
    }

    fn has_picture(&self, name: &str) -> bool {
        self.api.pictures.has(name)
    }

    fn picture(&self, name: &str) -> Result<Vec<u8>> {
        self.api.pictures.read(name, &self.api.downloads)
    }

    fn image(&self, repository: &ForgeRepository, source: &str) -> Result<Vec<u8>> {
        images::read(&self.api, repository, source)
    }

    fn comment_reach(&self) -> usize {
        write::COMMENT_REACH
    }

    fn save_comment(
        &self,
        pull: &ForgeId,
        commit: &str,
        comment: &NewComment,
    ) -> Result<ReviewThread> {
        write::save_comment(&self.api, pull, commit, comment)
    }

    fn edit_comment(&self, comment: &ForgeId, text: &str) -> Result<ReviewComment> {
        write::edit_comment(&self.api, comment, text)
    }

    fn delete_comment(&self, comment: &ForgeId) -> Result<()> {
        write::delete_comment(&self.api, comment)
    }

    fn reply(
        &self,
        pull: &ForgeId,
        thread: &ForgeId,
        text: &str,
        in_review: bool,
    ) -> Result<ReviewComment> {
        write::reply(&self.api, pull, thread, text, in_review)
    }

    fn set_resolved(&self, thread: &ForgeId, resolved: bool) -> Result<()> {
        write::set_resolved(&self.api, thread, resolved)
    }

    fn takes_own_verdict(&self) -> bool {
        false
    }

    fn takes_empty(&self, verdict: Verdict) -> bool {
        verdict == Verdict::Approved
    }

    fn send_review(&self, pull: &ForgeId, commit: &str, review: &NewReview) -> Result<()> {
        write::send_review(&self.api, pull, commit, review)
    }

    fn change_state(&self, pull: &ForgeId, change: StateChange) -> Result<()> {
        write::change_state(&self.api, pull, change)
    }

    fn merge(
        &self,
        repository: &ForgeRepository,
        plan: &MergePlan,
        merge: &Merge,
    ) -> Result<Option<MergeMethod>> {
        merge::merge(&self.api, repository, plan, merge)
    }

    fn enqueue(&self, repository: &ForgeRepository, plan: &MergePlan) -> Result<()> {
        merge::enqueue(&self.api, repository, plan)
    }
}

#[cfg(test)]
mod tests;
