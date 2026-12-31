//! The pull request a commit came with.

use anyhow::Result;
use model::{ForgeRepository, PullRequestState, PullRequestSummary};
use serde::Deserialize;
use serde_json::json;

use crate::{
    api::Api,
    pages::NodesAnswer,
    pull::{self, BriefAnswer},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepositoryAnswer {
    name_with_owner: String,
    /// `None` when the commit isn't on GitHub.
    object: Option<CommitAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitAnswer {
    associated_pull_requests: Option<NodesAnswer<FoundAnswer>>,
}

#[derive(Deserialize)]
struct FoundAnswer {
    repository: NamedAnswer,
    #[serde(flatten)]
    pull: BriefAnswer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NamedAnswer {
    name_with_owner: String,
}

/// While the commit isn't on the default branch, GitHub gives the one that merged it and every open
/// one that has it. Some are older ones whose branch was updated since. Before any has merged, those
/// above it in its stack are newer. In a fork it can give one of the original's, whose number is
/// another one's here.
pub(crate) fn read(
    api: &Api,
    repository: &ForgeRepository,
    commit: &str,
) -> Result<Option<PullRequestSummary>> {
    let query = format!(
        "query CameWith($owner: String!, $name: String!, $commit: GitObjectID!) {{
            viewer {{ login avatarUrl(size: 80) }}
            repository(owner: $owner, name: $name) {{
                nameWithOwner
                object(oid: $commit) {{ ... on Commit {{
                    associatedPullRequests(first: 100) {{ nodes {{
                        repository {{ nameWithOwner }} {}
                    }} }}
                }} }}
            }}
        }}",
        pull::brief_fields()
    );
    let variables = json!({ "commit": commit });
    let about = api.ask_about::<RepositoryAnswer>(repository, &query, variables)?;
    let RepositoryAnswer {
        name_with_owner: here,
        object: commit,
    } = about.repository;
    let pulls = commit.and_then(|commit| commit.associated_pull_requests);
    let pulls = pulls.into_iter().flatten();
    let pulls = pulls.filter(|found| found.repository.name_with_owner == here);
    let pulls = pulls.map(|found| found.pull.read());
    Ok(pulls.min_by_key(|pull| (pull.state != PullRequestState::Merged, pull.number)))
}
