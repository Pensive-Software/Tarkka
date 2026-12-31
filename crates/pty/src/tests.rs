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
        let shells = shell_at_home("/bin/sh", folder.path());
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

/// `shell` with `home` as its home folder, so it reads only the startup files there.
fn shell_at_home(shell: &str, home: &Path) -> Shells {
    let [home, user_shell] = [format!("HOME={}", home.display()), format!("SHELL={shell}")];
    // They name other startup files, or where those are.
    let unset = ["ENV", "BASH_ENV", "ZDOTDIR"].into_iter();
    let env = (["/usr/bin/env"].into_iter()).chain(unset.flat_map(|name| ["-u", name]));
    // Apple's bash otherwise starts by recommending zsh.
    let quiet = "BASH_SILENCE_DEPRECATION_WARNING=1";
    Shells::running(env.chain([&*home, &*user_shell, quiet, shell]))
}

/// Gives `check` what `command` prints and how it exits, in bash and, where it's installed, zsh.
/// `startup` is in the file an interactive shell reads, below the lines that Ubuntu's `.bashrc`
/// starts with. The home folder has a program called `tool` in `tools`. Ctrl C is typed once
/// `command` prints `ready`.
#[cfg(unix)]
fn run_in_each_shell(startup: &str, command: &str, check: impl Fn(&str, Exit)) {
    use std::{fs, os::unix::fs::PermissionsExt as _};

    let shells = [("/bin/bash", ".bashrc"), ("/bin/zsh", ".zshrc")];
    for (shell, startup_file) in shells {
        if !Path::new(shell).exists() {
            continue;
        }
        let home = tempfile::tempdir().unwrap();
        let [tools, folder] = ["tools", "project"].map(|name| home.path().join(name));
        fs::create_dir(&tools).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(tools.join("tool"), "#!/bin/sh\necho found\n").unwrap();
        fs::set_permissions(tools.join("tool"), fs::Permissions::from_mode(0o755)).unwrap();
        let startup = format!("case $- in *i*) ;; *) return ;; esac\n{startup}\n");
        fs::write(home.path().join(startup_file), startup).unwrap();
        fs::write(home.path().join(".profile"), ". ~/.bashrc\n").unwrap();
        // Ubuntu's bash otherwise starts with a hint about sudo.
        fs::write(home.path().join(".hushlogin"), "").unwrap();

        let size = GridSize {
            rows: 40,
            cols: 120,
        };
        let Pty {
            process, events, ..
        } = (shell_at_home(shell, home.path()).run(&folder, command, size)).unwrap();
        let mut printed = String::new();
        let mut interrupted = false;
        for event in futures::executor::block_on_stream(events) {
            match event {
                PtyEvent::Output(bytes) => printed.push_str(str::from_utf8(&bytes).unwrap()),
                PtyEvent::Exited(exit) => check(printed.trim(), exit),
            }
            if printed.contains("ready") && !interrupted {
                process.write(b"\x03").unwrap();
                interrupted = true;
            }
        }
    }
}

/// As nvm sets up npm, and `nvm` itself.
#[cfg(unix)]
#[test]
fn a_run_finds_what_an_interactive_shell_sets_up() {
    let startup = "PATH=~/tools:$PATH; use() { echo \"using $1\"; }; alias greet='echo hello'";
    run_in_each_shell(startup, "tool && use 24 && greet", |printed, exit| {
        assert_eq!(printed, "found\r\nusing 24\r\nhello");
        assert!(exit.success(), "{exit:?}");
    });
}

#[cfg(unix)]
#[test]
fn startup_files_cannot_take_over_or_move_a_run() {
    let startup = r#"
for inside in "$TMUX" "$ZELLIJ" "$STY"; do [ -z "$inside" ] && exec echo "took over"; done
cd /"#;
    let command = r#"echo "${PWD##*/} [$TMUX$ZELLIJ$STY]""#;
    run_in_each_shell(startup, command, |printed, _| {
        assert_eq!(printed, "project []");
    });
}

/// zsh can lose the signal that stops the job when the run ends just as the job starts.
#[cfg(unix)]
#[test]
fn a_run_ends_without_waiting_for_its_background_jobs() {
    let started = std::time::Instant::now();
    run_in_each_shell("", "sleep 20 & sleep 0.5; echo done", |printed, _| {
        assert_eq!(printed, "done");
    });
    assert!(started.elapsed().as_secs() < 20, "it waited for sleep");
}

#[cfg(unix)]
#[test]
fn ctrl_c_stops_a_run() {
    let command = "sh -c 'echo ready; exec sleep 20'; echo after";
    run_in_each_shell("", command, |printed, exit| {
        assert!(!printed.contains("after"), "{printed}");
        assert!(!exit.success(), "{exit:?}");
    });
}

#[cfg(unix)]
#[test]
fn ctrl_c_lets_a_program_clean_up_and_choose_its_exit_code() {
    let server = r#"sh -c 'trap "sleep 0.3; echo cleaned; exit 5" INT
echo ready; while :; do sleep 0.1; done'"#;
    run_in_each_shell("", server, |printed, exit| {
        assert!(printed.ends_with("cleaned"), "{printed}");
        assert_eq!(exit.code, 5, "{printed}");
    });
}

/// Windows can't delete a folder a program runs in, so Git leaves it there without its files.
#[test]
fn a_worktree_is_left_behind_as_an_empty_folder() {
    let folder = tempfile::tempdir().unwrap();
    assert!(Shells::default().left_behind(folder.path()));
}
