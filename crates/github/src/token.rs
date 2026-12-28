//! The token GitHub is read with, and the order of places it's looked for in.

use std::{env, fmt};

use anyhow::Result;
use model::{ForgeSignIn, TokenSource};

use crate::{cli::Cli, programs::Programs};

/// The variables GitHub's own command line tool reads, in its order.
const VARIABLES: [&str; 2] = ["GH_TOKEN", "GITHUB_TOKEN"];

pub(crate) const SIGN_IN: ForgeSignIn = ForgeSignIn {
    command: "gh auth login",
    site: "cli.github.com",
    variable: VARIABLES[0],
};

/// Its value is only for the request it's sent with, so `Debug` leaves it out.
#[derive(Clone)]
pub(crate) struct Token {
    pub value: String,
    pub source: TokenSource,
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Token")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub(crate) struct Tokens {
    variable: Option<Token>,
    cli: Cli,
}

impl Tokens {
    pub(crate) fn from_env(programs: Programs) -> Self {
        Self::new(|name| env::var(name).ok(), Cli::new(programs))
    }

    pub(crate) fn new(variable: impl Fn(&str) -> Option<String>, cli: Cli) -> Self {
        let variable = VARIABLES.into_iter().find_map(|name| {
            let value = variable(name)?.trim().to_owned();
            let source = TokenSource::Variable(name);
            (!value.is_empty()).then_some(Token { value, source })
        });
        Self { variable, cli }
    }

    /// Fails with [`model::ForgeProblem::NoToken`] when nothing has one.
    pub(crate) fn token(&self) -> Result<Token> {
        match &self.variable {
            Some(token) => Ok(token.clone()),
            None => Ok(Token {
                value: self.cli.token()?,
                source: TokenSource::Cli,
            }),
        }
    }
}

#[cfg(test)]
mod tests;
