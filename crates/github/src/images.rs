//! Reads the images people put in Markdown.

use anyhow::{Context as _, Result};
use model::ForgeRepository;
use serde_json::json;

use crate::api::{Api, Request};

/// The most bytes to read of one image. The largest of 160 in real pull requests was 4.7 MB.
const LARGEST_FILE: u64 = 10 * 1024 * 1024;

pub(crate) fn read(api: &Api, repository: &ForgeRepository, source: &str) -> Result<Vec<u8>> {
    let address = address(api, repository, source)?;
    api.downloads.read(&address, LARGEST_FILE, is_allowed)
}

/// Where GitHub's own page loads the image at `source` from. An image on someone else's server gets the
/// address of GitHub's copy, so that server never learns who looked at it. One that was uploaded to
/// GitHub gets an address that anyone can read for the next five minutes.
fn address(api: &Api, repository: &ForgeRepository, source: &str) -> Result<String> {
    let source = source
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;");
    let input = json!({
        "text": format!("<img src=\"{source}\">"),
        "mode": "gfm",
        // GitHub only makes an address for an upload when it knows the repository.
        "context": repository.path,
    });
    let reply = api.rest(Request::Post("markdown".into(), input.to_string()))?;
    let drawn = reply.body.split_once("<img ");
    let address = drawn.and_then(|(_, image)| image.split_once("src=\"")?.1.split_once('"'));
    let (address, _) = address.context("GitHub didn't draw the image")?;
    Ok(encoded(&address.replace("&amp;", "&")))
}

/// `address` with what an address can't have encoded, such as a space. GitHub gives one on its own hosts
/// back as someone wrote it.
fn encoded(address: &str) -> String {
    let parts = address.bytes().map(|byte| match byte.is_ascii_graphic() {
        true => char::from(byte).to_string(),
        false => format!("%{byte:02X}"),
    });
    parts.collect()
}

fn is_allowed(host: &str) -> bool {
    host == "github.com" || host.ends_with(".githubusercontent.com")
}

#[cfg(test)]
mod tests;
