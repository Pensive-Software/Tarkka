use gpui::prelude::*;
use model::{
    FileManager,
    fixtures::{self, TARKKA, TARKKA_ROOT},
};

use super::*;

#[gpui::test]
fn a_file_opens_in_the_file_manager_only_where_there_is_one(cx: &mut App) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    let worktree = ShownWorktree::new(projects, TARKKA, TARKKA_ROOT.into(), cx);
    let label = |file_manager, cx: &mut App| {
        cx.set_global(Desktop {
            file_manager,
            ..Desktop::default()
        });
        worktree.open_in_file_manager_label(Path::new("README.md"), cx)
    };
    let finder = FileManager::new("Finder", |_, _| {});
    assert_eq!(label(Some(finder), cx).as_deref(), Some("Open in Finder"));
    assert_eq!(label(None, cx), None);
}
