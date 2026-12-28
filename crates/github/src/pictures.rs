//! The profile pictures of the people and teams GitHub's answers name. They come from another host than
//! the API, so nothing here has the token.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use ureq::http::Uri;

/// Where GitHub keeps every picture. An address is only as good as the answer it was in, so no other
/// host is asked.
const HOST: &str = "avatars.githubusercontent.com";
/// Pictures 80 px wide take up to about 35 KB.
const LARGEST: u64 = 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Pictures {
    agent: ureq::Agent,
    /// By the login or the team's name.
    addresses: Mutex<HashMap<String, String>>,
}

impl Default for Pictures {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            // One could lead to another host.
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
    /// Keeps the address of each picture in `answer`, beside whose it is.
    pub(crate) fn note(&self, answer: &Value) {
        let mut found = Vec::new();
        find(answer, &mut found);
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
        let body = response.body_mut().with_config().limit(LARGEST);
        Ok(body.read_to_vec()?)
    }
}

fn is_allowed(address: &Uri) -> bool {
    address.scheme_str() == Some("https") && address.host() == Some(HOST)
}

fn find(answer: &Value, found: &mut Vec<(String, String)>) {
    match answer {
        Value::Array(items) => items.iter().for_each(|item| find(item, found)),
        Value::Object(fields) => {
            let text = |field| fields.get(field).and_then(Value::as_str);
            if let (Some(name), Some(address)) = (text("login").or(text("name")), text("avatarUrl"))
            {
                found.push((name.into(), address.into()));
            }
            fields.values().for_each(|value| find(value, found));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
