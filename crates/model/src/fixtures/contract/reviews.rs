//! The reviews contract: what every `ReviewBackend` must do with the reviews it saves.

use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use crate::{
    DiffLine, ReviewBackend, SavedComment, SavedFile, SavedPlace, SavedReview, Source, Texts,
};

/// A check of the reviews contract, run on a backend with nothing written to it yet.
pub type Check = fn(&dyn ReviewBackend);

/// Writes the module `$module` with a test for each check of the reviews contract. `$set_up` is
/// given the check, makes a backend with nothing written to it, and calls it with that.
#[macro_export]
macro_rules! reviews_contract {
    ($module:ident, $set_up:expr) => {
        $crate::reviews_contract!(@checks contract_tests($module, $set_up, reviews));
    };
    (@checks $then:ident($($with:tt)*)) => {
        $crate::$then! { $($with)*;
            self::{
                a_review_reads_as_it_was_written,
                each_source_of_each_worktree_has_a_review_of_its_own,
                an_empty_review_is_forgotten,
                old_reviews_are_forgotten_unless_they_have_comments,
            },
        }
    };
}

#[doc(hidden)]
pub const CHECKS: &[(&str, Check)] = crate::reviews_contract!(@checks contract_table());

const HARBOR: &str = "/code/harbor";

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn read_only(path: &str) -> SavedReview {
    SavedReview {
        comments: Vec::new(),
        files: vec![SavedFile {
            path: path.into(),
            id: Texts::default().id(),
            changed: 4,
            read: vec![0..1, 2..4],
            texts: None,
        }],
    }
}

fn commented(path: &str) -> SavedReview {
    let texts = Texts {
        old: "one\r\n\"two\"\n\n".into(),
        new: "\n'''ett'''\ttvå \\ \u{1f6a2}\r\nthree".into(),
    };
    let comment = |place, text: &str, included| SavedComment {
        path: path.into(),
        place,
        text: text.into(),
        included,
    };
    let lines = SavedPlace::Lines {
        lines: vec![DiffLine::Old(1), DiffLine::New(1)],
        diff: "-\"two\"\n+'''ett'''\t".into(),
    };
    let outdated = SavedPlace::Outdated(" gone\n".into());
    SavedReview {
        comments: vec![
            comment(lines, "Why?\n\n```rust\r\nlet \"it\" = 1;\n```\n", true),
            comment(outdated, "Never mind", false),
        ],
        files: vec![SavedFile {
            path: path.into(),
            id: texts.id(),
            changed: 2,
            read: Vec::new(),
            texts: Some(texts),
        }],
    }
}

fn a_review_reads_as_it_was_written(backend: &dyn ReviewBackend) {
    let harbor = Path::new(HARBOR);
    let source = Source::Uncommitted;
    assert_eq!(backend.read(harbor, &source).unwrap(), None);
    for review in [commented("src/gui/layout.rs"), read_only("README.md")] {
        backend.write(harbor, &source, &review, at(1)).unwrap();
        assert_eq!(backend.read(harbor, &source).unwrap(), Some(review));
    }
}

/// The last two worktrees have the same name.
fn each_source_of_each_worktree_has_a_review_of_its_own(backend: &dyn ReviewBackend) {
    let commit = Source::Commit("5e35ea9".into());
    let places = [
        (HARBOR, Source::Uncommitted),
        (HARBOR, commit.clone()),
        ("/code/lantern", commit.clone()),
        ("/work/lantern", commit),
    ];
    let review = |place: usize| read_only(&format!("{place}.rs"));
    for (place, (worktree, source)) in places.iter().enumerate() {
        let worktree = Path::new(worktree);
        backend
            .write(worktree, source, &review(place), at(1))
            .unwrap();
    }
    for (place, (worktree, source)) in places.iter().enumerate() {
        let read = backend.read(Path::new(worktree), source).unwrap();
        assert_eq!(read, Some(review(place)));
    }
}

fn an_empty_review_is_forgotten(backend: &dyn ReviewBackend) {
    let (harbor, source) = (Path::new(HARBOR), Source::Uncommitted);
    let empty = SavedReview::default();
    backend.write(harbor, &source, &empty, at(1)).unwrap();
    backend
        .write(harbor, &source, &read_only("a.rs"), at(1))
        .unwrap();
    backend.write(harbor, &source, &empty, at(2)).unwrap();
    assert_eq!(backend.read(harbor, &source).unwrap(), None);
}

fn old_reviews_are_forgotten_unless_they_have_comments(backend: &dyn ReviewBackend) {
    let harbor = Path::new(HARBOR);
    let commit = |sha: &'static str| Source::Commit(sha.into());
    backend.forget_read(at(100)).unwrap();
    let saved = [
        (commit("a1"), read_only("a.rs"), 50, false),
        (commit("a2"), read_only("a.rs"), 100, true),
        (commit("a3"), commented("a.rs"), 50, true),
    ];
    for (source, review, written, _) in &saved {
        backend.write(harbor, source, review, at(*written)).unwrap();
    }
    backend.forget_read(at(100)).unwrap();
    for (source, _, _, stays) in saved {
        assert_eq!(
            backend.read(harbor, &source).unwrap().is_some(),
            stays,
            "{source:?}"
        );
    }
}
