//! SHA-256 of text, which tells later whether it's still the same.

use sha2::{Digest, Sha256};

/// The SHA-256 of `parts` one after the other, in hex.
pub fn sha256<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update(part);
    }
    let bytes = digest.finalize();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
