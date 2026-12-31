//! A GitHub that gives invented answers, so no test reaches the network.

use std::{fmt, time::Duration};

use anyhow::Result;

use crate::{
    GitHub,
    api::{Api, NoAnswer, Reply, Request, Transport},
    cli::Cli,
    programs::Programs,
    ssh::Ssh,
    token::{Token, Tokens},
};

/// What every test signs in with.
pub(crate) const TOKEN: &str = "not-a-real-token";

/// Answers each request with what the function makes of it.
struct Answers<F>(F);

impl<F> fmt::Debug for Answers<F> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Answers")
    }
}

impl<F: Fn(Request) -> Result<Reply> + Send + Sync> Transport for Answers<F> {
    fn send(&self, token: &Token, request: Request) -> Result<Reply, NoAnswer> {
        assert_eq!(token.value, TOKEN);
        Ok((self.0)(request)?)
    }

    fn pause(&self, _: Duration) {}
}

/// An API that `answer` answers, signed in through `GH_TOKEN`.
pub(crate) fn api(answer: impl Fn(Request) -> Result<Reply> + Send + Sync + 'static) -> Api {
    Api::new(tokens(), Answers(answer))
}

/// A GitHub on this machine without any programs.
pub(crate) fn github_with(api: Api) -> GitHub {
    let ssh = Ssh::new(Programs::default());
    GitHub { api, ssh }
}

/// The programs of a machine that only has `name`, which is the shell script `script` and works
/// until the folder is dropped.
#[cfg(unix)]
pub(crate) fn only_program(name: &str, script: &str) -> (tempfile::TempDir, Programs) {
    let folder = tempfile::tempdir().unwrap();
    write_program(&folder.path().join(name), script);
    let programs = Programs::looking_in(folder.path());
    (folder, programs)
}

#[cfg(unix)]
pub(crate) fn write_program(path: &std::path::Path, script: &str) {
    // Another process writes it. Linux won't run a file that's open for writing, and a program
    // another test starts meanwhile would inherit it open.
    let written = std::process::Command::new("sh")
        .args(["-c", r#"printf '%s' "$1" > "$2" && chmod +x "$2""#, "sh"])
        .arg(format!("#!/bin/sh\n{script}\n"))
        .arg(path)
        .status();
    assert!(written.unwrap().success());
}

pub(crate) fn tokens() -> Tokens {
    let variable = |name: &str| (name == "GH_TOKEN").then(|| TOKEN.into());
    Tokens::new(variable, Cli::new(Programs::default()))
}

pub(crate) fn ok(body: impl ToString) -> Reply {
    Reply {
        status: 200,
        body: body.to_string(),
        ..Reply::default()
    }
}
