use super::*;
use model::fixtures::contract::pty::Sample;

// Runs a shell that reads none of the developer's startup files, since one that starts tmux
// or asks a question would hang the test.
model::pty_contract!(keeps_the_contract, |check| {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join(".git"), "gitdir: elsewhere").unwrap();
    if cfg!(windows) {
        // `/d` skips the AutoRun commands in the registry.
        let shells = Shells::running(["cmd.exe", "/d"]);
        let sample = Sample {
            folder: folder.path(),
            deleted: &folder.path().join("deleted"),
            pwd: "cd",
            size: None,
        };
        check(&shells, &sample);
    } else {
        // An interactive sh runs the file `$ENV` names.
        let shells = Shells::running(["/usr/bin/env", "-u", "ENV", "/bin/sh"]);
        // A shell prints the folder with its symlinks resolved, as macOS's temporary folder
        // has one.
        let folder = folder.path().canonicalize().unwrap();
        let sample = Sample {
            folder: &folder,
            deleted: &folder.join("deleted"),
            pwd: "pwd",
            size: Some("stty size"),
        };
        check(&shells, &sample);
    }
});

/// Windows can't delete a folder a program runs in, so Git leaves it there without its files.
#[test]
fn a_worktree_is_left_behind_as_an_empty_folder() {
    let folder = tempfile::tempdir().unwrap();
    assert!(Shells::default().left_behind(folder.path()));
}
