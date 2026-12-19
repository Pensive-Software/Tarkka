use super::*;
use crate::{Earlier, GitBackend, Trust, fixtures::FakeGit};

/// Each sample worktree's files, index and HEAD read back as the changes its samples list.
#[test]
fn every_sample_reads_back_as_its_samples_say() {
    let git = FakeGit::default();
    for (repository, _) in super::super::repositories() {
        let root = repository.root;
        let read = git
            .changes(&root, Trust::Trusted, Earlier::up_to(usize::MAX), None)
            .unwrap();
        let declared = samples_in(&root).unwrap().changes();
        assert_eq!(format!("{read:#?}"), format!("{declared:#?}"), "{root:?}");
    }
}
