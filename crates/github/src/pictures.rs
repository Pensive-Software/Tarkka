//! Reads the profile pictures of the people and teams in GitHub's answers, which give the full address
//! of each.

use std::{collections::HashMap, sync::Mutex};

use anyhow::{Context as _, Result};
use serde_json::Value;

use crate::downloads::Downloads;

/// The only host that's asked for a picture.
const HOST: &str = "avatars.githubusercontent.com";
/// The most bytes to read of one picture, far more than a profile picture needs. The largest of 22 that
/// were measured was 34 KB.
const LARGEST_FILE: u64 = 1024 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Pictures {
    /// The address of each picture, by the person's login or the team's name.
    addresses: Mutex<HashMap<String, String>>,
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

    pub(crate) fn read(&self, name: &str, downloads: &Downloads) -> Result<Vec<u8>> {
        let addresses = self.addresses.lock().expect("not poisoned");
        let address = addresses.get(name).cloned();
        drop(addresses);
        let address = address.context("GitHub never named them")?;
        downloads.read(&address, LARGEST_FILE, |host| host == HOST)
    }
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
