use super::*;

#[test]
fn only_gits_own_titles_name_what_was_merged() {
    let from = |title| merged_from(title);
    assert_eq!(from("Merge branch 'side' into main"), Some("side"));
    assert_eq!(
        from("Merge remote-tracking branch 'origin/main'"),
        Some("origin/main")
    );
    assert_eq!(from("Merge tag 'v1.2'"), Some("v1.2"));
    assert_eq!(from("Fix the user's bug"), None);
    assert_eq!(from("Merge the user's fix"), None);
}
