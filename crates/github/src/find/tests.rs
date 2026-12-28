use serde_json::json;

use super::*;
use crate::{
    api::Request,
    programs::Programs,
    test_support::{api, ok},
};

/// The path of the repository found, from remotes on GitHub at `paths`, each a fork of the one in
/// `forks` beside it. One that isn't there has no parent, and GitHub hides those of `hidden`.
fn found(
    paths: &[&str],
    forks: &'static [(&str, &str)],
    hidden: &'static [&str],
) -> Option<String> {
    fn repository(path: &str, forks: &[(&str, &str)]) -> Value {
        let parent = forks.iter().find(|(fork, _)| *fork == path);
        let parent = parent.map(|(_, parent)| repository(parent, forks));
        json!({ "id": path, "parent": parent })
    }
    let api = api(move |request| {
        let Request::Query(body) = request else {
            panic!("only queries are expected");
        };
        let body: Value = serde_json::from_str(&body)?;
        let variable = |name: String| Some(body["variables"][name].as_str()?.to_owned());
        let mut data = Map::new();
        for index in 0.. {
            let Some(owner) = variable(format!("owner{index}")) else {
                break;
            };
            let path = format!("{owner}/{}", variable(format!("name{index}")).unwrap());
            let seen = !hidden.contains(&path.as_str());
            let seen = seen.then(|| repository(&path, forks));
            data.insert(format!("r{index}"), seen.into());
        }
        Ok(ok(json!({ "data": data })))
    });
    let remotes: Vec<_> = paths.iter().map(|it| format!("github.com/{it}")).collect();
    let ssh = Ssh::new(Programs::default());
    let found = find(&api, &ssh, &remotes).unwrap();
    found.map(|repository| repository.path)
}

#[test]
fn the_original_is_chosen_over_its_forks_wherever_it_is_listed() {
    let forks = &[("vera/ferry", "ferry/ferry"), ("amal/ferry", "vera/ferry")];
    for paths in [
        ["vera/ferry", "ferry/ferry", "amal/ferry"],
        ["ferry/ferry", "amal/ferry", "vera/ferry"],
        ["amal/ferry", "vera/ferry", "ferry/ferry"],
    ] {
        assert_eq!(found(&paths, forks, &[]).unwrap(), "ferry/ferry");
    }
    // Of a fork and a fork of it, without the original.
    let paths = ["amal/ferry", "vera/ferry"];
    assert_eq!(found(&paths, forks, &[]).unwrap(), "vera/ferry");
    // The one between them isn't a remote.
    let paths = ["amal/ferry", "ferry/ferry"];
    assert_eq!(found(&paths, forks, &[]).unwrap(), "ferry/ferry");
}

#[test]
fn the_first_is_chosen_when_none_is_a_fork_of_another() {
    let paths = ["vera/lighthouse", "ferry/ferry"];
    assert_eq!(found(&paths, &[], &[]).unwrap(), "vera/lighthouse");
    let hidden = &["vera/ferry", "ferry/ferry"];
    let paths = ["vera/ferry", "ferry/ferry"];
    assert_eq!(found(&paths, &[], hidden).unwrap(), "vera/ferry");
}

#[test]
fn one_repository_is_found_without_asking_github() {
    let api = api(|_| panic!("it asked GitHub"));
    let remotes = [
        "/srv/git/ferry",
        "git.example.com/ferry/ferry",
        "github.com/ferry",
        "ssh.github.com/ferry/ferry",
        "github.com/Ferry/ferry",
    ];
    let ssh = Ssh::new(Programs::default());
    let found = find(&api, &ssh, &remotes.map(String::from)).unwrap();
    let expected = ForgeRepository {
        remote: "ssh.github.com/ferry/ferry".into(),
        path: "ferry/ferry".into(),
        issues: "https://github.com/ferry/ferry/issues/".into(),
    };
    assert_eq!(found, Some(expected));
}

#[cfg(unix)]
#[test]
fn a_host_that_the_ssh_config_leads_to_github_is_on_it() {
    let script = r#"for host; do :; done
case "$host" in github.com-work) echo "hostname github.com";; *) echo "hostname $host";; esac"#;
    let (_folder, programs) = crate::test_support::only_program("ssh", script);
    let api = api(|_| panic!("it asked GitHub"));
    let remotes = ["git.example.com/ferry/tides", "github.com-work/ferry/ferry"];
    let found = find(&api, &Ssh::new(programs), &remotes.map(String::from));
    let found = found.unwrap().unwrap();
    // Git fetches from the remote as it's written.
    assert_eq!(found.remote, "github.com-work/ferry/ferry");
    assert_eq!(found.path, "ferry/ferry");
}
