use super::*;

#[test]
fn a_key_is_claimed_until_its_last_claim_drops() {
    let claims = Claims::default();
    let first = claims.claim("push");
    let second = claims.claim("push");
    assert!(claims.claimed(&"push"));
    assert!(!claims.claimed(&"pull"));
    drop(first);
    assert!(claims.claimed(&"push"));
    drop(second);
    assert!(!claims.claimed(&"push"));
}
