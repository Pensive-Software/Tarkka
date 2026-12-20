use gpui::TestAppContext;

use super::*;

/// Harbor's sample is partway through a merge with a conflict left.
fn harbor() -> Changes {
    let git = model::fixtures::FakeGit::default();
    let harbor = std::path::Path::new("~/code/harbor");
    model::GitBackend::changes(
        &git,
        harbor,
        model::Trust::Trusted,
        model::Earlier::up_to(0),
        None,
    )
    .unwrap()
}

/// Mid-merge, the commands Git would refuse aren't listed.
#[gpui::test]
fn mid_merge_only_what_git_allows_is_listed(cx: &mut TestAppContext) {
    crate::test_support::init(cx);
    let keymap = cx.update(|cx| cx.key_bindings());
    let keymap = keymap.borrow();
    let listed = |changes: &Changes| -> Vec<SharedString> {
        let open = changes.uncommitted.first().map(|file| file.path.as_path());
        let commands = commands(Some(&"main".into()), Some(changes), open, &keymap);
        commands.into_iter().map(|(_, it)| it.name).collect()
    };
    let refused = [
        "Switch branch…",
        "Merge into main…",
        "Pull",
        "Restore stash…",
        "Stash changes",
        "Discard changes to palette.rs",
        "Discard all changes",
        "Amend last commit…",
        "Undo last commit",
    ];
    let settled = listed(&model::fixtures::changes());
    let merging = listed(&harbor());
    for name in refused {
        assert!(settled.iter().any(|it| it == name), "{name} isn't listed");
        assert!(!merging.iter().any(|it| it == name), "{name} is listed");
    }
    assert!(merging.iter().any(|it| it == "Abort merge"));
}
