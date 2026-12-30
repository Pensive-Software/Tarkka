//! The checks on a commit, as GitHub has them, without the runs a newer one replaced.

use anyhow::Result;
use jiff::Timestamp;
use model::{Check, CheckState};
use serde::Deserialize;

use crate::{
    api::Api,
    pages::{PageAnswer, Paged},
};

/// The checks on a pull request's newest commit.
#[derive(Deserialize)]
pub(crate) struct RollupAnswer {
    id: String,
    contexts: PageAnswer<ContextAnswer>,
}

/// GitHub has two kinds of check: a run, which apps and its own workflows make, and a status, which
/// older services set.
#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum ContextAnswer {
    CheckRun(CheckRunAnswer),
    #[serde(rename_all = "camelCase")]
    StatusContext {
        context: String,
        state: StatusStateAnswer,
        target_url: Option<String>,
        #[serde(default)]
        is_required: bool,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckRunAnswer {
    name: String,
    /// `None` until it ends.
    conclusion: Option<ConclusionAnswer>,
    started_at: Option<Timestamp>,
    completed_at: Option<Timestamp>,
    details_url: Option<String>,
    #[serde(default)]
    is_required: bool,
    check_suite: CheckSuiteAnswer,
}

/// The runs that one app, or one run of a workflow, made together.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckSuiteAnswer {
    id: String,
    created_at: Timestamp,
    app: Option<AppAnswer>,
    workflow_run: Option<WorkflowRunAnswer>,
}

#[derive(Deserialize)]
struct AppAnswer {
    slug: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkflowRunAnswer {
    run_number: u64,
    event: String,
    workflow: WorkflowAnswer,
}

#[derive(Deserialize)]
struct WorkflowAnswer {
    id: String,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum ConclusionAnswer {
    Success,
    Neutral,
    Skipped,
    Cancelled,
    /// The ones that count as failed, and any GitHub adds later.
    #[serde(other)]
    Failure,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum StatusStateAnswer {
    Success,
    Pending,
    Expected,
    #[serde(other)]
    Failure,
}

/// Asks whether the pull request numbered `required_by` needs each to pass, which takes GitHub longer.
fn contexts(required_by: Option<usize>) -> Paged {
    let required = required_by.map(|number| format!("isRequired(pullRequestNumber: {number})"));
    let required = required.unwrap_or_default();
    let run = "name conclusion startedAt completedAt detailsUrl checkSuite { id createdAt \
               app { slug } workflowRun { runNumber event workflow { id } } }";
    Paged {
        on: "StatusCheckRollup",
        field: "contexts",
        item: format!(
            "__typename ... on CheckRun {{ {run} {required} }} \
             ... on StatusContext {{ context state targetUrl {required} }}"
        ),
    }
}

/// What to read of a pull request's `statusCheckRollup`, for a [`RollupAnswer`].
pub(crate) fn fields(required_by: Option<usize>) -> String {
    format!("id {}", contexts(required_by).first())
}

/// Each check, in GitHub's order. A commit nothing checks has no `rollup`.
pub(crate) fn read(
    api: &Api,
    rollup: Option<RollupAnswer>,
    required_by: Option<usize>,
) -> Result<Vec<Check>> {
    let Some(RollupAnswer {
        id,
        contexts: first,
    }) = rollup
    else {
        return Ok(Vec::new());
    };
    let all: Vec<ContextAnswer> = contexts(required_by).all(api, &id, first)?;
    let runs = || {
        all.iter().filter_map(|context| match context {
            ContextAnswer::CheckRun(run) => Some(run),
            ContextAnswer::StatusContext { .. } => None,
        })
    };
    let kept = all.iter().filter(|context| match context {
        ContextAnswer::CheckRun(run) => !runs().any(|newer| newer.replaces(run)),
        ContextAnswer::StatusContext { .. } => true,
    });
    Ok(kept.map(ContextAnswer::check).collect())
}

impl CheckRunAnswer {
    /// Whether this is from a newer run of the same workflow, and either of the same check or in
    /// place of one that was cancelled. A cancelled job can lose its name: one of a matrix is called
    /// `build (${{ matrix.name }})` when it's cancelled before it starts. Two checks in one suite
    /// never replace each other, since two jobs can share a name.
    fn replaces(&self, older: &Self) -> bool {
        let (suite, other) = (&self.check_suite, &older.check_suite);
        suite.id != other.id
            && suite.source() == other.source()
            && suite.age() > other.age()
            && (self.name == older.name || older.conclusion == Some(ConclusionAnswer::Cancelled))
    }
}

impl CheckSuiteAnswer {
    /// What makes the same checks again: a workflow started by the same kind of event, or an app.
    fn source(&self) -> (Option<&str>, Option<&str>) {
        match &self.workflow_run {
            Some(run) => (Some(&run.workflow.id), Some(&run.event)),
            None => (self.app.as_ref().map(|app| app.slug.as_str()), None),
        }
    }

    /// Greater for a newer one from the same source.
    fn age(&self) -> (Option<u64>, Timestamp) {
        let number = self.workflow_run.as_ref().map(|run| run.run_number);
        (number, self.created_at)
    }
}

impl ContextAnswer {
    fn check(&self) -> Check {
        match self {
            Self::CheckRun(run) => {
                // GitHub gives one it skipped the time it decided to.
                let ran = run.conclusion != Some(ConclusionAnswer::Skipped);
                let time = |at: Option<Timestamp>| at.filter(|_| ran).map(Into::into);
                Check {
                    name: run.name.clone().into(),
                    state: match run.conclusion {
                        None => CheckState::Running,
                        Some(ConclusionAnswer::Success) => CheckState::Passed,
                        Some(ConclusionAnswer::Neutral | ConclusionAnswer::Skipped) => {
                            CheckState::Skipped
                        }
                        Some(ConclusionAnswer::Cancelled | ConclusionAnswer::Failure) => {
                            CheckState::Failed
                        }
                    },
                    started: time(run.started_at),
                    ended: time(run.completed_at),
                    log: run.details_url.clone(),
                    required: run.is_required,
                }
            }
            Self::StatusContext {
                context,
                state,
                target_url,
                is_required,
            } => Check {
                name: context.clone().into(),
                state: match state {
                    StatusStateAnswer::Success => CheckState::Passed,
                    StatusStateAnswer::Pending | StatusStateAnswer::Expected => CheckState::Running,
                    StatusStateAnswer::Failure => CheckState::Failed,
                },
                started: None,
                ended: None,
                log: target_url.clone(),
                required: *is_required,
            },
        }
    }
}

#[cfg(test)]
mod tests;
