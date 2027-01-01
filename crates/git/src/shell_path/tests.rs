use std::{fs, path::Path, time::Instant};

use rustix::process::test_kill_process;
use tempfile::TempDir;

use super::*;

/// How to start bash and, where it's installed, zsh, each with a home folder of its own. `startup`
/// is in the file an interactive shell reads, below the lines that Ubuntu's `.bashrc` starts with.
pub(crate) fn shells_with(startup: &str) -> Vec<(TempDir, Vec<OsString>)> {
    let shells = [("/bin/bash", ".bashrc"), ("/bin/zsh", ".zshrc")].into_iter();
    let installed = shells.filter(|(shell, _)| Path::new(shell).exists());
    let at_home = installed.map(|(shell, startup_file)| {
        let home = tempfile::tempdir().unwrap();
        let startup = format!("case $- in *i*) ;; *) return ;; esac\n{startup}\n");
        fs::write(home.path().join(startup_file), startup).unwrap();
        fs::write(home.path().join(".profile"), ". ~/.bashrc\n").unwrap();
        let set_home = format!("HOME={}", home.path().display());
        // They name other startup files, or where those are.
        let unset = ["ENV", "BASH_ENV", "ZDOTDIR"].into_iter();
        let env = (["/usr/bin/env"].into_iter()).chain(unset.flat_map(|name| ["-u", name]));
        let argv = env.chain([&*set_home, shell]).map(Into::into).collect();
        (home, argv)
    });
    at_home.collect()
}

#[test]
fn startup_files_that_print_ask_or_open_tmux_still_give_the_path() {
    let startup = r#"
[ "$TERM" = dumb ] && return
for inside in "$TMUX" "$ZELLIJ" "$STY"; do [ -z "$inside" ] && exec echo "took over"; done
echo hello
read answer
read answer </dev/tty
sleep 20 &
PATH=~/tools:$PATH"#;
    for (home, argv) in shells_with(startup) {
        let started = Instant::now();
        let path = read(&argv, Duration::from_secs(30)).unwrap();
        assert!(started.elapsed().as_secs() < 15, "it waited for sleep");
        let first = env::split_paths(&path).next();
        assert_eq!(first, Some(home.path().join("tools")), "{argv:?}");
    }
}

#[test]
fn a_shell_that_ends_early_gives_no_path_at_once() {
    for (_home, argv) in shells_with("echo hello; exit") {
        let started = Instant::now();
        assert_eq!(read(&argv, Duration::from_secs(30)), None, "{argv:?}");
        assert!(started.elapsed().as_secs() < 15, "it waited for the limit");
    }
}

#[test]
fn a_shell_that_hangs_is_stopped_with_what_it_started() {
    for (home, argv) in shells_with("sleep 60 & echo $! > ~/job; wait") {
        assert_eq!(read(&argv, Duration::from_secs(5)), None, "{argv:?}");
        let job = fs::read_to_string(home.path().join("job")).unwrap();
        let job = Pid::from_raw(job.trim().parse().unwrap()).unwrap();
        let stopped = Instant::now();
        while test_kill_process(job).is_ok() {
            assert!(stopped.elapsed().as_secs() < 10, "{argv:?} left it running");
            thread::sleep(Duration::from_millis(20));
        }
    }
}
