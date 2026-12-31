use std::{path::PathBuf, sync::Arc};

use gpui::{AppContext as _, TestAppContext};

use super::*;
use crate::fixtures::{self, FakeGit};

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
