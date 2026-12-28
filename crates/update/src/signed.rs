//! The signature on the list of releases, without which Tarkka installs nothing. It's what stops
//! someone who gets into the update server from sending everyone a Tarkka of their own.
//!
//! The list is signed with `ssh-keygen -Y sign`, by a security key such as a YubiKey. One signature
//! covers every kind of computer, and it's in the same file as the list, so the server never has one
//! without the other:
//!
//! ```json
//! {
//!   "releases": "{\"channels\": {\"win-x64\": {\"Assets\": []}}}",
//!   "signature": "-----BEGIN SSH SIGNATURE-----\n..."
//! }
//! ```
//!
//! `releases` is a string because the signature is of its exact bytes. An old list stays valid, so a
//! server can hold back an update, but it can't take Tarkka back to an older version.

use std::collections::HashMap;

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use ssh_key::{Algorithm, PublicKey, SshSig};
use velopack::VelopackAssetFeed;

/// The keys that can sign a release, each on a line of its own. Any one is enough, so losing one
/// doesn't leave every installed Tarkka without updates. An installed Tarkka trusts them until it
/// updates to one that doesn't.
///
/// They're made with `ssh-keygen -t ed25519-sk -O verify-required`, which has the security key ask
/// for its PIN. `TARKKA_UPDATE_KEYS` names others when Tarkka is built, to try an update out.
pub const KEYS: &str = match option_env!("TARKKA_UPDATE_KEYS") {
    Some(keys) => keys,
    None => include_str!("../release_keys.pub"),
};

/// What the signature says it's for. Without it, anything else that the same key signed, such as a
/// commit, could pass for a list.
const NAMESPACE: &str = "tarkka-releases";

/// What a security key says it did before it signed: it was touched, and it was given its PIN.
const TOUCHED: u8 = 1;
const GIVEN_PIN: u8 = 1 << 2;

#[derive(Deserialize)]
struct Signed {
    releases: String,
    signature: String,
}

#[derive(Deserialize)]
struct Releases {
    channels: HashMap<String, VelopackAssetFeed>,
}

/// The releases `list` has for `channel`, if one of `keys` signed it.
pub fn releases(list: &str, channel: &str, keys: &str) -> Result<VelopackAssetFeed> {
    let list: Signed = serde_json::from_str(list).context("The release list can't be read")?;
    check(&list, keys).context("The release list isn't signed by Pensive Software")?;
    let mut releases: Releases =
        serde_json::from_str(&list.releases).context("The release list can't be read")?;
    // A kind of computer with no releases yet has nothing to update to.
    let none = VelopackAssetFeed { Assets: Vec::new() };
    Ok(releases.channels.remove(channel).unwrap_or(none))
}

fn check(list: &Signed, keys: &str) -> Result<()> {
    let signature = SshSig::from_pem(&list.signature)?;
    let keys: Vec<_> = keys
        .lines()
        .map(PublicKey::from_openssh)
        .collect::<Result<_, _>>()?;
    let key = keys
        .iter()
        .find(|key| key.key_data() == signature.public_key())
        .context("Tarkka doesn't know the key that signed it")?;
    key.verify(NAMESPACE, list.releases.as_bytes(), &signature)?;
    if key.algorithm() == Algorithm::SkEd25519 {
        // The signature covers these too, but `verify` leaves what they say to its caller.
        let [.., did, _, _, _, _] = signature.signature_bytes() else {
            anyhow::bail!("The signature is too short");
        };
        let needed = TOUCHED | GIVEN_PIN;
        ensure!(
            did & needed == needed,
            "The key signed without a touch and its PIN"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests;
