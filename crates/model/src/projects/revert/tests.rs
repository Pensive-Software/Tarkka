use std::{path::PathBuf, sync::Arc};

use gpui::{AppContext as _, TestAppContext};

use super::*;
use crate::fixtures::{self, FakeGit};

#[gpui::test]
async fn a_revert_is_undone_once_and_a_refused_undo_can_be_tried_again(cx: &mut TestAppContext) {
    let root = PathBuf::from(fixtures::DOTFILES_ROOT);
    let notes = PathBuf::from("notes.md");
    let git = Arc::new(FakeGit::default());
    git.write_file(&root, &notes, b"one\n").unwrap();
    let added = [notes.clone()];
    git.set_staged(&root, Trust::Trusted, &added, true).unwrap();
    git.commit(&root, Trust::Trusted, "Add notes").unwrap();
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    let revert = projects.update(cx, |projects, cx| {
        let sha = projects.changes(&root, cx).unwrap().head.clone().unwrap();
        projects.revert(&root, sha, cx)
    });
    revert.await.unwrap();

    git.write_file(&root, &notes, b"made again\n").unwrap();
    let undo = projects.update(cx, |projects, cx| projects.undo_revert(&root, cx));
    assert!(undo.await.is_err());
    let offered = projects.read_with(cx, |projects, cx| {
        let state = projects.read_worktree(&root, cx).unwrap();
        state.reverted().is_some()
    });
    assert!(offered);

    git.delete_file(&root, Trust::Trusted, &notes).unwrap();
    let [first, second] = projects.update(cx, |projects, cx| {
        [(); 2].map(|()| projects.undo_revert(&root, cx))
    });
    first.await.unwrap();
    second.await.unwrap();
    let text = git.read_file(&root, &notes).unwrap();
    assert_eq!(text, crate::Version::Text("one\n".into()));
}

#[gpui::test]
async fn a_refused_revert_names_the_edited_files_it_needs(cx: &mut TestAppContext) {
    let git = FakeGit::default();
    let root = PathBuf::from(fixtures::DOTFILES_ROOT);
    let [notes, list, other] = ["notes.md", "list.md", "other.md"].map(PathBuf::from);
    let write = |path: &PathBuf, text: &str| {
        git.write_file(&root, path, text.as_bytes()).unwrap();
    };
    write(&notes, "one\n");
    write(&list, "one\n");
    let added = [notes.clone(), list.clone()];
    git.set_staged(&root, Trust::Trusted, &added, true).unwrap();
    git.commit(&root, Trust::Trusted, "Add notes").unwrap();
    for path in [&notes, &list, &other] {
        write(path, "edited\n");
    }
    let projects = cx.new(|_| fixtures::trusting(Arc::new(git)));
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    let revert = projects.update(cx, |projects, cx| {
        let sha = projects.changes(&root, cx).unwrap().head.clone().unwrap();
        projects.revert(&root, sha, cx)
    });
    let refused = revert.await.unwrap_err().to_string();
    assert!(
        refused.starts_with("list.md, notes.md have edits of yours."),
        "{refused}"
    );
}
