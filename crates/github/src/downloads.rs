//! Downloads files from the hosts GitHub keeps them on, which aren't its API's. Those must never get the
//! person's token, so this file doesn't handle the token at all.

use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use ureq::http::{Response, Uri, header::LOCATION};

/// GitHub answers with one or two for a file of a release or a repository.
const MOST_REDIRECTS: usize = 4;

#[derive(Debug)]
pub(crate) struct Downloads(ureq::Agent);

impl Default for Downloads {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            // `follow` follows them itself, to check each host.
            .max_redirects(0)
            .user_agent("Tarkka")
            .timeout_global(Some(Duration::from_secs(30)));
        Self(config.build().into())
    }
}

impl Downloads {
    /// Reads the file at `address`, unless it has more than `largest` bytes.
    pub(crate) fn read(
        &self,
        address: &str,
        largest: u64,
        is_allowed: fn(&str) -> bool,
    ) -> Result<Vec<u8>> {
        let ask = |address: &Uri| Ok(self.0.get(address).call()?);
        let mut response = follow(address, is_allowed, ask)?;
        let body = response.body_mut().with_config().limit(largest);
        Ok(body.read_to_vec()?)
    }
}

/// What `ask` answers at the end of the redirects from `address`. People write addresses in what GitHub
/// sends, and following any of them could make Tarkka send requests to a server that isn't GitHub's. So
/// only a host that `is_allowed` is asked, also when another one leads to it.
fn follow<Body>(
    address: &str,
    is_allowed: fn(&str) -> bool,
    ask: impl Fn(&Uri) -> Result<Response<Body>>,
) -> Result<Response<Body>> {
    let mut address: Uri = address.parse()?;
    for _ in 0..=MOST_REDIRECTS {
        let host = address.host().unwrap_or_default();
        ensure!(
            address.scheme_str() == Some("https") && is_allowed(host),
            "\"{host}\" isn't one of GitHub's hosts for this"
        );
        let response = ask(&address)?;
        if !response.status().is_redirection() {
            return Ok(response);
        }
        let next = response.headers().get(LOCATION);
        address = next.context("it leads nowhere")?.to_str()?.parse()?;
    }
    bail!("it redirects too often")
}

#[cfg(test)]
mod tests;
