use super::*;
use crate::Head;

#[test]
fn a_remote_reads_the_same_however_it_was_cloned() {
    for url in [
        "https://github.com/Pensive-Software/Tarkka.git",
        "https://user@GitHub.com:443/Pensive-Software/Tarkka/",
        "git@github.com:Pensive-Software/Tarkka.git",
        "ssh://git@github.com/Pensive-Software/Tarkka",
    ] {
        assert_eq!(
            remote_key(url),
            "github.com/Pensive-Software/Tarkka",
            "{url}"
        );
    }
    assert_eq!(remote_key("/srv/git/tarkka.git"), "/srv/git/tarkka");
}

#[test]
fn a_folder_belongs_to_the_deepest_worktree_around_it() {
    let worktree = |path: &str| Worktree {
        path: path.into(),
        head: Head::Detached("5e35ea9".into()),
        last_change: std::time::SystemTime::UNIX_EPOCH,
        uncommitted: 0,
        commits_only_here: 0,
    };
    let repository = Repository {
        root: "/code/app".into(),
        worktrees: vec![
            worktree("/code/app"),
            worktree("/code/app/.worktrees/fix"),
            worktree("/code/app-wt/feature"),
        ],
        ..Repository::default()
    };
    for (picked, worktree) in [
        ("/code/app/src", "/code/app"),
        ("/code/app/.worktrees/fix/src", "/code/app/.worktrees/fix"),
        ("/code/app-wt/feature", "/code/app-wt/feature"),
        ("/elsewhere", "/code/app"),
    ] {
        let found = repository.worktree_containing(Path::new(picked));
        assert_eq!(found, Path::new(worktree), "{picked}");
    }
}

#[test]
fn new_work_on_the_base_starts_from_its_newest_copy() {
    let at = |seconds| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
    let branch = |name: &str, seconds| Branch {
        name: name.to_string().into(),
        last_commit: at(seconds),
        upstream: None,
    };
    let remote = |remote, seconds| RemoteBranch::new(remote, "main", at(seconds));
    let repository = Repository {
        branches: vec![branch("main", 20), branch("dev", 10)],
        remote_branches: vec![
            remote("origin", 30),
            remote("fork", 40),
            remote("team/mirror", 50),
        ],
        ..Repository::default()
    };
    let start = |name, remote| repository.base_start(name, remote);
    assert_eq!(start("main", None).as_deref(), Some("origin/main"));
    assert_eq!(start("main", Some("fork")).as_deref(), Some("fork/main"));
    assert_eq!(
        start("main", Some("team/mirror")).as_deref(),
        Some("team/mirror/main")
    );
    assert_eq!(start("dev", None).as_deref(), Some("dev"));
    assert_eq!(start("gone", None), None);
}

#[test]
fn a_new_worktree_goes_beside_the_repository_unless_told_where() {
    let repository = Repository {
        root: "/code/app".into(),
        ..Repository::default()
    };
    assert_eq!(
        repository.worktree_folder("fix/crash", None),
        Path::new("/code/app-worktrees/fix-crash")
    );
    assert_eq!(
        repository.worktree_folder("fix/crash", Some(Path::new("/worktrees"))),
        Path::new("/worktrees/fix-crash")
    );
}
