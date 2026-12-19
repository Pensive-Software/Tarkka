use super::*;

#[test]
fn every_language_with_a_comment_is_in_the_catalog_once() {
    let catalog = registrations();
    let mut listed: Vec<&str> = Vec::new();
    for (_, languages) in COMMENTS {
        listed.extend(*languages);
    }
    for language in &listed {
        let found = catalog.iter().any(|entry| entry.id == *language);
        assert!(found, "{language} isn't a bundled language");
    }
    let count = listed.len();
    listed.sort_unstable();
    listed.dedup();
    assert_eq!(listed.len(), count, "a language is listed twice");
}
