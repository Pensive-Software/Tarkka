use super::*;
use model::fixtures::contract::pty::Sample;

// Runs a shell that reads none of the developer's startup files, since one that starts tmux
// or asks a question would hang the test.
model::pty_contract!(keeps_the_contract, |check| {
    let folder = tempfile::tempdir().unwrap();
    if cfg!(windows) {
        // `/d` skips the AutoRun commands in the registry.
        let shells = Shells::running(["cmd.exe", "/d"]);
        let sample = Sample {
            folder: folder.path(),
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
            pwd: "pwd",
            size: Some("stty size"),
        };
        check(&shells, &sample);
    }
});
