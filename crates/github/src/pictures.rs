//! Reads the profile pictures of the people and teams in GitHub's answers. GitHub keeps pictures on
//! another host than its API. That host must never get the person's token, so this file doesn't handle
//! the token at all.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use ureq::http::Uri;

/// The only host that's asked for a picture. GitHub's answers give the full address of each picture, and
/// following any address in an answer could make Tarkka send requests to a server that isn't GitHub's.
const HOST: &str = "avatars.githubusercontent.com";
/// The most bytes to read of one picture, far more than a profile picture needs. The largest of 22 that
/// were measured was 34 KB.
const LARGEST_FILE: u64 = 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Pictures {
    agent: ureq::Agent,
    /// The address of each picture, by the person's login or the team's name.
    addresses: Mutex<HashMap<String, String>>,
}

impl Default for Pictures {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            // A redirect could lead to a host other than `HOST`.
            .max_redirects(0)
            .user_agent("Tarkka")
            .timeout_global(Some(Duration::from_secs(15)));
        Self {
            agent: config.build().into(),
            addresses: Mutex::default(),
        }
    }
}

impl Pictures {
    pub(crate) fn keep_addresses(&self, answer: &Value) {
        let mut found = Vec::new();
        find_addresses(answer, &mut found);
        let mut addresses = self.addresses.lock().expect("not poisoned");
        addresses.extend(found);
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        let addresses = self.addresses.lock().expect("not poisoned");
        addresses.contains_key(name)
    }

    pub(crate) fn read(&self, name: &str) -> Result<Vec<u8>> {
        let addresses = self.addresses.lock().expect("not poisoned");
        let address = addresses.get(name).cloned();
        drop(addresses);
        let address: Uri = address.context("GitHub never named them")?.parse()?;
        ensure!(
            is_allowed(&address),
            "{address} isn't one of GitHub's pictures"
        );
        let mut response = self.agent.get(address).call()?;
        let body = response.body_mut().with_config().limit(LARGEST_FILE);
        Ok(body.read_to_vec()?)
    }
}

fn is_allowed(address: &Uri) -> bool {
    address.scheme_str() == Some("https") && address.host() == Some(HOST)
}

fn find_addresses(answer: &Value, found: &mut Vec<(String, String)>) {
    match answer {
        Value::Array(items) => items.iter().for_each(|item| find_addresses(item, found)),
        Value::Object(fields) => {
            let text = |field| fields.get(field).and_then(Value::as_str);
            if let (Some(name), Some(address)) = (text("login").or(text("name")), text("avatarUrl"))
            {
                found.push((name.into(), address.into()));
            }
            fields
                .values()
                .for_each(|value| find_addresses(value, found));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
