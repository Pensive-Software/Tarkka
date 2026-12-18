// Planted test for the audit-tests eval. It never joins the test suite.
// It would go in the `tests` module of crates/model/src/fixtures/fake_recent.rs.

/// Every launch test stands the fake in for `recent.toml`, so it has to read back the way the
/// file does.
#[test]
fn the_fake_reads_back_like_the_recent_file() {
    let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let project = |root: &str, seconds| RecentProject {
        root: root.into(),
        worktree: root.into(),
        opened: at(seconds),
    };
    let fake = FakeRecent::default();
    fake.write(&[project("/a", 100), project("/b", 200)]).unwrap();
    let roots: Vec<_> = fake.read().unwrap().into_iter().map(|it| it.root).collect();
    assert_eq!(roots, [PathBuf::from("/b"), "/a".into()]);
}
