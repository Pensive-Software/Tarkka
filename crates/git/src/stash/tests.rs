use super::*;

#[test]
fn a_subject_gives_the_branch_and_message() {
    let stash = |subject: &str| parse(&format!("5e35ea9\t1800000000\t{subject}")).unwrap();
    let on = stash("On feat/palette: palette.rs: a: b");
    assert_eq!(on.branch.as_deref(), Some("feat/palette"));
    assert_eq!(on.message, "palette.rs: a: b");
    let wip = stash("WIP on main: 7d57b11 init");
    assert_eq!(wip.branch.as_deref(), Some("main"));
    assert_eq!(wip.message, "7d57b11 init");
    assert_eq!(stash("On (no branch): detached").branch, None);
    let autostash = stash("autostash");
    assert_eq!(autostash.branch, None);
    assert_eq!(autostash.message, "autostash");
}
