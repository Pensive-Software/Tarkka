//! The open pull requests, a part at a time.

use anyhow::Result;
use model::{ForgeRepository, NextPart, PullRequestPart};
use serde::Deserialize;
use serde_json::json;

use crate::{
    api::Api,
    pages::PageAnswer,
    pull::{self, PullRequestSummaryAnswer},
};

/// How many are in a part. On a repository with 70 checks to a pull request, 25 take 3 to 4 seconds
/// and 100 take up to 10, which is when GitHub gives up.
const PART: usize = 25;

/// A repository, with some of its open pull requests.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenAnswer {
    pull_requests: PullRequestsAnswer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequestsAnswer {
    total_count: usize,
    #[serde(flatten)]
    page: PageAnswer<PullRequestSummaryAnswer>,
}

pub(crate) fn open(
    api: &Api,
    repository: &ForgeRepository,
    after: Option<&NextPart>,
) -> Result<PullRequestPart> {
    let query = format!(
        "query Open($owner: String!, $name: String!, $after: String) {{
            viewer {{ login avatarUrl(size: 80) }}
            repository(owner: $owner, name: $name) {{
                pullRequests(
                    states: OPEN, first: {PART}, after: $after,
                    orderBy: {{ field: UPDATED_AT, direction: DESC }}
                ) {{ totalCount pageInfo {{ hasNextPage endCursor }} nodes {{ {} }} }}
            }}
        }}",
        pull::fields(None)
    );
    let after = after.map(|NextPart(cursor)| cursor);
    let about = api.ask_about::<OpenAnswer>(repository, &query, json!({ "after": after }))?;
    let PullRequestsAnswer { total_count, page } = about.repository.pull_requests;
    let next = page.next().map(NextPart);
    let pulls = page
        .items
        .into_iter()
        .map(|pull| pull.read(api, None).map(|(pull, _)| pull));
    Ok(PullRequestPart {
        me: about.me.into(),
        pulls: pulls.collect::<Result<_>>()?,
        total: total_count,
        next,
    })
}
