use std::path::Path;

use model::{Earlier, ForgeBackend as _, GitBackend as _, ReviewPlace, Trust};

use super::*;

#[test]
fn each_one_opens_from_the_project_with_the_lines_its_list_says() {
    let (git, root) = (git(), Path::new(ROOT));
    let project = git.repository(root, Trust::Trusted).unwrap();
    let forge = FakeForge::with_all(open(), full());
    let repository = forge.find(&project.identity.remotes).unwrap().unwrap();
    for pull in open().open {
        let commits = PullRequestCommits::new(&repository, &pull);
        let compared = git
            .pull_request_changes(root, Trust::Trusted, &commits)
            .unwrap();
        let added: usize = compared.files.iter().map(|file| file.added).sum();
        let removed: usize = compared.files.iter().map(|file| file.removed).sum();
        assert_eq!(
            (added, removed),
            (pull.added, pull.removed),
            "{}",
            pull.title
        );
        let full = forge.pull_request(&repository, pull.number).unwrap();
        assert!(!full.description.is_empty());
        let changed = |thread: &ReviewThread| {
            matches!(thread.place, ReviewPlace::Lines { .. })
                && compared.files.iter().any(|file| file.path == thread.path)
        };
        assert!(full.threads.iter().all(changed), "{}", pull.title);
    }
}

#[test]
fn the_project_has_every_file_and_is_partway_through_a_branch() {
    let (git, root) = (git(), Path::new(ROOT));
    let files = git.files(root, Trust::Trusted).unwrap().files;
    assert!(files::on_main().keys().all(|path| files.contains(path)));

    let earlier = Earlier::up_to(usize::MAX);
    let changes = git.changes(root, Trust::Trusted, earlier, None).unwrap();
    assert_eq!(changes.uncommitted.len(), 3);
    let pushed: Vec<_> = changes.commits.iter().map(|it| it.pushed).collect();
    assert_eq!(pushed, [false, true]);
    assert_eq!(changes.earlier.len(), 8);
}
