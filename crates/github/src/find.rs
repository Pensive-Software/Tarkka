//! Which of a repository's remotes are on GitHub, and which of those is the original.

use std::collections::HashMap;

use anyhow::Result;
use model::ForgeRepository;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{api::Api, ssh::Ssh};

/// The names GitHub's server goes by in a remote. `ssh.` is for networks that block SSH's port.
const HOSTS: [&str; 3] = ["github.com", "ssh.github.com", "www.github.com"];

pub(crate) fn find(api: &Api, ssh: &Ssh, remotes: &[String]) -> Result<Option<ForgeRepository>> {
    let mut asked = HashMap::new();
    let mut leads_here = |host: &str| {
        let ask = || ssh.server(host).is_some_and(|server| is_github(&server));
        is_github(host) || *asked.entry(host.to_owned()).or_insert_with(ask)
    };
    let mut found: Vec<ForgeRepository> = Vec::new();
    let repositories = (remotes.iter()).filter_map(|remote| on_github(remote, &mut leads_here));
    for repository in repositories {
        let same = |other: &ForgeRepository| other.path.eq_ignore_ascii_case(&repository.path);
        if !found.iter().any(same) {
            found.push(repository);
        }
    }
    let original = match found.len() {
        0 => return Ok(None),
        1 => 0,
        _ => original(&forks(api, &found)?),
    };
    Ok(Some(found.swap_remove(original)))
}

fn is_github(host: &str) -> bool {
    HOSTS.contains(&host)
}

fn on_github(remote: &str, mut leads_here: impl FnMut(&str) -> bool) -> Option<ForgeRepository> {
    let (host, path) = remote.split_once('/')?;
    let (owner, name) = path.split_once('/')?;
    let repository = !owner.is_empty() && !name.is_empty() && !name.contains('/');
    (repository && leads_here(host)).then(|| ForgeRepository {
        remote: remote.into(),
        path: path.into(),
        issues: format!("https://{}/{path}/issues/", HOSTS[0]),
    })
}

/// A repository, and the one it was forked from.
#[derive(Deserialize)]
struct ForkAnswer {
    id: String,
    parent: Option<Box<ForkAnswer>>,
}

impl ForkAnswer {
    /// The repositories it came from, its parent first.
    fn origins(&self) -> impl Iterator<Item = &str> {
        let parents = std::iter::successors(self.parent.as_deref(), |it| it.parent.as_deref());
        parents.map(|parent| parent.id.as_str())
    }
}

/// Each of `repositories` as GitHub knows it, or `None` for one the token can't see.
fn forks(api: &Api, repositories: &[ForgeRepository]) -> Result<Vec<Option<ForkAnswer>>> {
    let mut parameters = String::new();
    let mut fields = String::new();
    let mut variables = Map::new();
    for (index, repository) in repositories.iter().enumerate() {
        let (owner, name) = repository.path.split_once('/').unwrap_or_default();
        parameters += &format!("$owner{index}: String!, $name{index}: String!, ");
        fields += &format!("r{index}: repository(owner: $owner{index}, name: $name{index}) ");
        fields += "{ id parent { id parent { id parent { id } } } }\n";
        variables.insert(format!("owner{index}"), owner.into());
        variables.insert(format!("name{index}"), name.into());
    }
    let query = format!("query Forks({parameters}) {{\n{fields}}}");
    let mut answer: HashMap<String, Option<ForkAnswer>> =
        api.ask(&query, Value::Object(variables))?;
    let taken = (0..repositories.len()).map(|index| answer.remove(&format!("r{index}")).flatten());
    Ok(taken.collect())
}

/// The index of the one that others are forks of and that isn't a fork of any of them, or the
/// first.
fn original(forks: &[Option<ForkAnswer>]) -> usize {
    let known = || forks.iter().flatten();
    let has_fork = |id: &str| known().any(|fork| fork.origins().any(|origin| origin == id));
    let original = forks.iter().position(|fork| {
        fork.as_ref().is_some_and(|fork| {
            let forked_here = |origin| known().any(|other| other.id == origin);
            has_fork(&fork.id) && !fork.origins().any(forked_here)
        })
    });
    original.unwrap_or(0)
}

#[cfg(test)]
mod tests;
