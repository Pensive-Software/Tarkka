use sha2::{Digest as _, Sha256};
use ssh_key::{
    HashAlg, Signature, SigningKey,
    private::{Ed25519Keypair, PrivateKey},
    public::{KeyData, SkEd25519},
};

use super::*;

const LIST: &str = r#"{
    "channels": {"test": {"Assets": [{"Version": "0.2.0"}]}, "broken": {"Assets": 1}},
    "later": 1
}"#;

fn private_key(seed: u8) -> PrivateKey {
    Ed25519Keypair::from_seed(&[seed; 32]).into()
}

fn sign(key: &impl SigningKey, message: &[u8]) -> Signature {
    key.try_sign(message).unwrap()
}

fn signed(releases: &str, signature: &SshSig) -> String {
    let signature = signature.to_string();
    serde_json::json!({ "releases": releases, "signature": signature }).to_string()
}

/// `LIST` signed for `namespace` by a key that isn't on a security key, and that key.
fn signed_by(seed: u8, namespace: &str) -> (String, String) {
    let key = private_key(seed);
    let signature = key.sign(namespace, HashAlg::Sha512, LIST.as_bytes());
    let public = key.public_key().to_openssh().unwrap();
    (signed(LIST, &signature.unwrap()), public)
}

/// `LIST` signed as a security key does, saying it `did` this first, and that key.
fn signed_by_security_key(did: u8) -> (String, String) {
    let application = "ssh:tarkka-releases";
    let signer = private_key(1);
    let public = signer.public_key().key_data().ed25519().unwrap();
    let key: KeyData = SkEd25519::new(*public, application).into();
    let message = SshSig::signed_data(NAMESPACE, HashAlg::Sha512, LIST.as_bytes()).unwrap();
    let after = [did, 0, 0, 0, 7];
    let (application, message) = (Sha256::digest(application), Sha256::digest(message));
    let whole = [application.as_slice(), &after, &message].concat();
    let signature = [sign(&signer, &whole).as_bytes(), &after].concat();
    let signature = Signature::new(Algorithm::SkEd25519, signature).unwrap();
    let signature = SshSig::new(key.clone(), NAMESPACE, HashAlg::Sha512, signature).unwrap();
    let public = PublicKey::new(key, "").to_openssh().unwrap();
    (signed(LIST, &signature), public)
}

fn versions(feed: VelopackAssetFeed) -> Vec<String> {
    feed.Assets
        .into_iter()
        .map(|package| package.Version)
        .collect()
}

#[test]
fn it_reads_a_list_that_ssh_keygen_signed() {
    let list = include_str!("ssh_keygen/releases.json");
    let key = include_str!("ssh_keygen/key.pub");
    assert_eq!(versions(releases(list, "test", key).unwrap()), ["0.2.0"]);
}

#[test]
fn any_of_the_keys_can_sign() {
    let (_, first) = signed_by(1, NAMESPACE);
    let (list, second) = signed_by(2, NAMESPACE);
    let keys = format!("{first}\n{second}\n");
    assert_eq!(versions(releases(&list, "test", &keys).unwrap()), ["0.2.0"]);
    releases(&list, "test", &first).unwrap_err();
    releases(&list, "test", "").unwrap_err();
}

#[test]
fn a_changed_list_isnt_signed() {
    let (list, key) = signed_by(1, NAMESPACE);
    let changed = list.replace("0.2.0", "0.3.0");
    assert_ne!(list, changed);
    releases(&changed, "test", &key).unwrap_err();
}

#[test]
fn a_signature_for_something_else_isnt_one() {
    let (list, key) = signed_by(1, "git");
    releases(&list, "test", &key).unwrap_err();
}

#[test]
fn a_security_key_has_to_be_touched_and_given_its_pin() {
    let (list, key) = signed_by_security_key(TOUCHED | GIVEN_PIN);
    assert_eq!(versions(releases(&list, "test", &key).unwrap()), ["0.2.0"]);
    for did in [0, TOUCHED, GIVEN_PIN] {
        let (list, key) = signed_by_security_key(did);
        let error = releases(&list, "test", &key).unwrap_err();
        assert!(
            format!("{error:#}").contains("without a touch"),
            "{error:#}"
        );
    }
    // What it did is signed too, so it can't be changed after.
    let (honest, key) = signed_by_security_key(TOUCHED);
    let signed: Signed = serde_json::from_str(&honest).unwrap();
    let signature = SshSig::from_pem(&signed.signature).unwrap();
    let mut bytes = signature.signature_bytes().to_vec();
    let flags = bytes.len() - 5;
    bytes[flags] |= GIVEN_PIN;
    let forged = Signature::new(Algorithm::SkEd25519, bytes).unwrap();
    let forged = SshSig::new(
        signature.public_key().clone(),
        NAMESPACE,
        HashAlg::Sha512,
        forged,
    );
    let forged = self::signed(LIST, &forged.unwrap());
    releases(&forged, "test", &key).unwrap_err();
}

#[test]
fn a_computer_with_no_releases_yet_has_none() {
    let (list, key) = signed_by(1, NAMESPACE);
    assert!(versions(releases(&list, "other", &key).unwrap()).is_empty());
}

#[test]
fn a_mistake_in_another_channel_changes_nothing_here() {
    let (list, key) = signed_by(1, NAMESPACE);
    assert_eq!(versions(releases(&list, "test", &key).unwrap()), ["0.2.0"]);
    releases(&list, "broken", &key).unwrap_err();
}

#[test]
fn an_error_never_says_what_an_unsigned_list_does() {
    let lie = "Download the new one from elsewhere";
    let (_, key) = signed_by(1, NAMESPACE);
    let lists = [
        serde_json::json!(lie),
        serde_json::json!({ lie: lie }),
        serde_json::json!({ "releases": lie, "signature": lie }),
    ];
    for list in lists {
        let error = releases(&list.to_string(), "test", &key).unwrap_err();
        assert!(!format!("{error:#}").contains(lie), "{error:#}");
    }
}

#[test]
fn only_security_keys_can_sign_releases() {
    let keys: Result<Vec<_>, _> = include_str!("../../release_keys.pub")
        .lines()
        .map(PublicKey::from_openssh)
        .collect();
    let keys = keys.unwrap();
    // With one, losing it would leave every installed Tarkka without updates.
    assert!(keys.len() > 1, "There are {} keys", keys.len());
    for key in keys {
        assert_eq!(key.algorithm(), Algorithm::SkEd25519, "{}", key.comment());
    }
}
