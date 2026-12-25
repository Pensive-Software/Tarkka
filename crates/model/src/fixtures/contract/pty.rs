//! The PTY contract: what every `PtyBackend` must do with the shells and commands it runs.

use std::{path::Path, time::Duration};

use futures::channel::mpsc;

use crate::{Emulator, Exit, GridSize, Pty, PtyBackend, PtyEvent, PtyProcess};

/// What the PTY checks run on: a shell in `folder`, which must exist, with `pwd` as the command
/// that prints its working folder there and `size`, when that shell has one, as the command that
/// prints its rows and columns. What a check types ends with `exit`, so a shell that runs nothing
/// still ends its events. `folder` holds a worktree, and the one at `deleted` was deleted.
pub struct Sample<'a> {
    pub folder: &'a Path,
    pub deleted: &'a Path,
    pub pwd: &'a str,
    pub size: Option<&'a str>,
}

/// A check of the PTY contract, run on a backend and its sample.
pub type Check = fn(&dyn PtyBackend, &Sample);

/// Writes the module `$module` with a test for each check of the PTY contract. `$set_up` is given
/// the check, makes a backend and a sample for it, and calls it with them.
#[macro_export]
macro_rules! pty_contract {
    ($module:ident, $set_up:expr) => {
        $crate::pty_contract!(@checks contract_tests($module, $set_up, pty));
    };
    (@checks $then:ident($($with:tt)*)) => {
        $crate::$then! { $($with)*;
            self::{
                a_shell_starts_only_in_a_folder_that_exists,
                a_shell_runs_what_is_typed_in_its_folder,
                a_resized_terminal_reaches_the_shell,
                a_killed_shell_exits_without_success,
                a_dropped_process_ends_the_events,
                a_command_runs_only_in_a_folder_that_exists,
                a_run_prints_and_exits_with_its_code,
                only_a_deleted_worktree_is_left_behind,
            },
        }
    };
}

#[doc(hidden)]
pub const CHECKS: &[(&str, Check)] = crate::pty_contract!(@checks contract_table());

const SHELL_SIZE: GridSize = GridSize {
    rows: 40,
    cols: 120,
};

/// How long a shell gets to exit once a check has typed `exit` or stopped it.
const SHELL_EXITS_WITHIN: Duration = Duration::from_secs(30);

fn a_shell_starts_only_in_a_folder_that_exists(backend: &dyn PtyBackend, sample: &Sample) {
    assert!(
        backend
            .shell(&sample.folder.join("no-such-folder"), SHELL_SIZE)
            .is_err(),
        "a shell starts in a folder that doesn't exist"
    );
}

fn a_shell_runs_what_is_typed_in_its_folder(backend: &dyn PtyBackend, sample: &Sample) {
    let Sample { folder, pwd, .. } = *sample;
    let Pty {
        program,
        process,
        events,
    } = backend.shell(folder, SHELL_SIZE).unwrap();
    assert!(!program.is_empty(), "the shell has no name");
    let marker = "tarkka-contract";
    let echo = format!("echo {marker}");
    process
        .write(format!("{echo}\r{pwd}\rexit\r").as_bytes())
        .unwrap();
    let (lines, exit) = shown_until_exit(events, Some(&*process), SHELL_SIZE);
    assert!(exit.success(), "{exit:?}\n{lines:#?}");
    let echoed = lines
        .iter()
        .any(|line| line.ends_with(marker) && !line.ends_with(&echo));
    assert!(echoed, "{lines:#?}");
    let folder = folder.display().to_string();
    assert!(printed(&lines, &folder), "not in {folder}: {lines:#?}");
}

/// Passes for a shell with no command that prints its size.
fn a_resized_terminal_reaches_the_shell(backend: &dyn PtyBackend, sample: &Sample) {
    let Sample { folder, size, .. } = *sample;
    let Some(size) = size else {
        return;
    };
    let Pty {
        process, events, ..
    } = backend.shell(folder, SHELL_SIZE).unwrap();
    let resized = GridSize {
        rows: 30,
        cols: 100,
    };
    process.resize(resized).unwrap();
    process.write(format!("{size}\rexit\r").as_bytes()).unwrap();
    let (lines, _) = shown_until_exit(events, Some(&*process), resized);
    let expected = format!("{} {}", resized.rows, resized.cols);
    assert!(printed(&lines, &expected), "{lines:#?}");
}

fn a_killed_shell_exits_without_success(backend: &dyn PtyBackend, sample: &Sample) {
    let folder = sample.folder;
    let Pty {
        process, events, ..
    } = backend.shell(folder, SHELL_SIZE).unwrap();
    process.kill().unwrap();
    let (_, exit) = shown_until_exit(events, Some(&*process), SHELL_SIZE);
    assert!(!exit.success(), "{exit:?}");
}

/// Closing a terminal drops its process, and nothing else would end the shell.
fn a_dropped_process_ends_the_events(backend: &dyn PtyBackend, sample: &Sample) {
    let folder = sample.folder;
    let Pty {
        process, events, ..
    } = backend.shell(folder, SHELL_SIZE).unwrap();
    drop(process);
    shown_until_exit(events, None, SHELL_SIZE);
}

fn a_command_runs_only_in_a_folder_that_exists(backend: &dyn PtyBackend, sample: &Sample) {
    let folder = sample.folder.join("no-such-folder");
    assert!(
        (backend.run(&folder, "echo", SHELL_SIZE)).is_err(),
        "a command runs in a folder that doesn't exist"
    );
}

fn a_run_prints_and_exits_with_its_code(backend: &dyn PtyBackend, sample: &Sample) {
    let folder = sample.folder;
    let marker = "tarkka-contract";
    let Pty {
        process, events, ..
    } = backend
        .run(folder, &format!("echo {marker}"), SHELL_SIZE)
        .unwrap();
    let (lines, exit) = shown_until_exit(events, Some(&*process), SHELL_SIZE);
    assert!(exit.success(), "{exit:?}\n{lines:#?}");
    assert!(printed(&lines, marker), "{lines:#?}");

    // sh prints what's in the quotes, and cmd the quotes too. Either keeps both spaces, and
    // neither adds the backslashes of a command line quoted for a C program rather than a shell.
    let Pty {
        process, events, ..
    } = backend.run(folder, r#"echo "a  b""#, SHELL_SIZE).unwrap();
    let (lines, exit) = shown_until_exit(events, Some(&*process), SHELL_SIZE);
    assert!(exit.success(), "{exit:?}\n{lines:#?}");
    let quoted = lines
        .iter()
        .any(|line| line.trim().trim_matches('"') == "a  b");
    assert!(quoted, "{lines:#?}");

    let Pty {
        process, events, ..
    } = backend.run(folder, "exit 3", SHELL_SIZE).unwrap();
    let (lines, exit) = shown_until_exit(events, Some(&*process), SHELL_SIZE);
    assert_eq!(exit.code, 3, "{lines:#?}");
}

fn only_a_deleted_worktree_is_left_behind(backend: &dyn PtyBackend, sample: &Sample) {
    let Sample {
        folder, deleted, ..
    } = *sample;
    assert!(backend.left_behind(deleted));
    assert!(!backend.left_behind(folder), "it's still there");
    // As on a drive that was unplugged, which takes the folder's parent with it.
    let unreachable = deleted.join("worktree");
    assert!(!backend.left_behind(&unreachable), "it's out of reach");
}

/// A shell that reads what was typed before its prompt showed prints its answer after the prompt,
/// on the same line.
fn printed(lines: &[String], output: &str) -> bool {
    lines.iter().any(|line| line.ends_with(output))
}

/// The screen's lines once the events end, as a terminal of `size` shows them, and how the
/// program exited. The terminal's answers to the program go to `process` while it's held. Fails
/// with what the screen shows if the events haven't ended within [`SHELL_EXITS_WITHIN`].
fn shown_until_exit(
    mut events: mpsc::UnboundedReceiver<PtyEvent>,
    process: Option<&dyn PtyProcess>,
    size: GridSize,
) -> (Vec<String>, Exit) {
    const POLL: Duration = Duration::from_millis(10);
    let mut emulator = Emulator::new(size);
    let lines = |emulator: &Emulator| -> Vec<String> {
        let contents = emulator.screen().contents();
        contents.lines().map(str::to_owned).collect()
    };
    let mut exit = None;
    let mut waited = Duration::ZERO;
    loop {
        match events.try_recv() {
            Ok(event) => {
                assert!(exit.is_none(), "{event:?} came after the exit");
                match event {
                    PtyEvent::Output(bytes) => {
                        let answers = emulator.process(&bytes);
                        if let Some(process) = process.filter(|_| !answers.is_empty()) {
                            process.write(&answers).ok();
                        }
                    }
                    PtyEvent::Exited(exited) => exit = Some(exited),
                }
            }
            Err(mpsc::TryRecvError::Closed) => break,
            Err(mpsc::TryRecvError::Empty) => {
                let shown = lines(&emulator);
                assert!(
                    waited < SHELL_EXITS_WITHIN,
                    "the events didn't end within {SHELL_EXITS_WITHIN:?}: {shown:#?}"
                );
                std::thread::sleep(POLL);
                waited += POLL;
            }
        }
    }
    (
        lines(&emulator),
        exit.expect("the events end with the exit"),
    )
}
