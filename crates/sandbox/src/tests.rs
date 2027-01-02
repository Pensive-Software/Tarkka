#![expect(
    unsafe_code,
    reason = "the tests check the sandbox through the same OS calls a program in it would make"
)]
use std::{io::Read as _, net::TcpListener, path::Path};

use super::*;

/// Set to what [`probe`] tries, when this executable runs as a sandboxed program.
const PROBE: &str = "TARKKA_SANDBOX_PROBE";

/// Not a test of its own: in a sandbox, with [`PROBE`] set, it tries each of its steps, such as
/// `read <path>`, separated by `|`, and prints whether each worked.
#[test]
fn probe() {
    let Some(plan) = std::env::var_os(PROBE) else {
        return;
    };
    for step in plan.to_string_lossy().split('|') {
        let (what, target) = step.split_once(' ').unwrap();
        let worked = match what {
            "read" => fs::read(target).is_ok(),
            "see" => Path::new(target).exists(),
            "write" => fs::write(target, "written").is_ok(),
            // With what it takes to run code of its own in that process.
            #[cfg(windows)]
            "control" => {
                use windows_sys::Win32::{Foundation::CloseHandle, System::Threading as threading};

                let access = threading::PROCESS_CREATE_THREAD
                    | threading::PROCESS_VM_OPERATION
                    | threading::PROCESS_VM_WRITE;
                // SAFETY: a plain call, whose handle, if it gives one, is closed here.
                unsafe {
                    let process = threading::OpenProcess(access, 0, target.parse().unwrap());
                    !process.is_null() && CloseHandle(process) != 0
                }
            }
            // Windows drops a sandbox's packets rather than refuse them, so this doesn't wait
            // for the system's own timeout.
            "connect" => std::net::TcpStream::connect_timeout(
                &target.parse().unwrap(),
                std::time::Duration::from_secs(3),
            )
            .is_ok(),
            // Takes a connection from itself, as two programs of one build would.
            "listen" => TcpListener::bind(target).is_ok_and(|listener| {
                let address = listener.local_addr().unwrap();
                let timeout = std::time::Duration::from_secs(3);
                std::net::TcpStream::connect_timeout(&address, timeout).is_ok()
                    && listener.accept().is_ok()
            }),
            "complain" => {
                eprintln!("probe: complained of {target}");
                true
            }
            "env" => std::env::var_os(target).is_some(),
            "lookup" => std::net::ToSocketAddrs::to_socket_addrs(target).is_ok(),
            #[cfg(unix)]
            "socketpair" => {
                let kind = match target {
                    "stream" => libc::SOCK_STREAM,
                    "datagram" => libc::SOCK_DGRAM,
                    "seqpacket" => libc::SOCK_SEQPACKET,
                    "raw" => libc::SOCK_RAW,
                    _ => panic!("no socket kind called {target}"),
                };
                let mut fds = [0; 2];
                // SAFETY: it writes two descriptors, which are closed here.
                let made = unsafe { libc::socketpair(libc::AF_UNIX, kind, 0, fds.as_mut_ptr()) };
                for fd in fds.into_iter().filter(|_| made == 0) {
                    // SAFETY: the call made it, and nothing else holds it.
                    unsafe { libc::close(fd) };
                }
                made == 0
            }
            // Refused by the filter, rather than failing as the kernel might, such as for no
            // keyring to find.
            #[cfg(target_os = "linux")]
            "keyring" => {
                const GET_KEYRING_ID: libc::c_long = 0;
                const SESSION_KEYRING: libc::c_long = -3;
                // SAFETY: a plain call, which asks for the session keyring's number.
                let asked =
                    unsafe { libc::syscall(libc::SYS_keyctl, GET_KEYRING_ID, SESSION_KEYRING, 0) };
                asked >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::EACCES)
            }
            // As the filter refuses it, rather than as the kernel does for a group's leader.
            #[cfg(target_os = "linux")]
            "leave" => {
                // SAFETY: plain calls, which change only this process's group.
                let left = match target {
                    "session" => unsafe { libc::setsid() },
                    _ => unsafe { libc::setpgid(0, 0) },
                };
                left >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::EACCES)
            }
            // Waits until Tarkka closes its input, or kills it.
            "wait" => std::io::stdin().read_to_end(&mut Vec::new()).is_ok(),
            _ => panic!("no step called {what}"),
        };
        println!(
            "probe: {what} {}",
            if worked { "worked" } else { "refused" }
        );
    }
}

/// Runs [`probe`] in a sandbox with `policy`, and returns what it printed about each step.
fn run_probe(policy: Policy, steps: &[String]) -> Vec<String> {
    run_probe_reporting(policy, steps, &|_| {})
}

/// [`run_probe`], telling `report` how far setting up the sandbox has got.
fn run_probe_reporting(policy: Policy, steps: &[String], report: Report<'_>) -> Vec<String> {
    let command = Command::new(std::env::current_exe().unwrap(), policy);
    probe_with(command, steps, report)
}

/// [`run_probe_reporting`], with `command`, which runs this executable.
fn probe_with(mut command: Command, steps: &[String], report: Report<'_>) -> Vec<String> {
    command
        .args(["tests::probe", "--exact", "--nocapture", "--test-threads=1"])
        .env(PROBE, steps.join("|"));
    let mut child = command.spawn_reporting(report).unwrap();
    drop(child.stdin.take());
    let mut output = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut output)
        .unwrap();
    child.wait().unwrap();
    output
        .lines()
        // The harness prints the first on the line naming the test.
        .filter_map(|line| line.split_once("probe: "))
        .map(|(_, step)| step.to_owned())
        .collect()
}

fn step(what: &str, path: &Path) -> String {
    format!("{what} {}", path.display())
}

#[test]
fn a_sandboxed_program_reaches_only_what_it_is_given() {
    let root = tempfile::tempdir().unwrap();
    let readable = root.path().join("readable");
    let writable = root.path().join("writable");
    let hidden = root.path().join("hidden");
    for folder in [&readable, &hidden] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("file.txt"), "there").unwrap();
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        read: vec![readable.clone()],
        write: vec![writable.clone()],
        state: Some(root.path().join("state")),
        network: false,
        listen: false,
    };
    let steps = [
        step("read", &readable.join("file.txt")),
        step("read", &hidden.join("file.txt")),
        step("write", &writable.join("new.txt")),
        step("write", &readable.join("new.txt")),
        step("write", &hidden.join("new.txt")),
        format!("connect {}", listener.local_addr().unwrap()),
        "env PATH".into(),
        // Which Cargo sets for the test, as anyone's tokens might be.
        "env CARGO_MANIFEST_DIR".into(),
    ];
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    let expected = [
        "read worked",
        "read refused",
        "write worked",
        "write refused",
        "write refused",
        "connect refused",
        "env worked",
        "env refused",
    ];
    assert_eq!(run_probe(policy.clone(), &steps), expected);
    assert_eq!(
        fs::read_to_string(writable.join("new.txt")).unwrap(),
        "written"
    );
    // A second start finds its folders granted already, and reaches the same.
    assert_eq!(run_probe(policy, &steps), expected);
}

#[test]
fn a_sandboxed_program_keeps_only_the_variables_it_needs_and_those_it_is_given() {
    let inherited = [
        ("PATH", "/bin"),
        ("GITHUB_TOKEN", "secret"),
        ("LC_ALL", "C"),
        ("https_proxy", "http://proxy"),
        ("CARGO_REGISTRIES_MIRROR_INDEX", "sparse+https://mirror"),
        ("CARGO_REGISTRIES_MIRROR_TOKEN", "secret"),
        ("CARGO_REGISTRY_TOKEN", "secret"),
        ("REMOVED", "gone"),
    ]
    .map(|(key, value)| (OsString::from(key), OsString::from(value)));
    let keys = |network: bool, settings: bool| {
        let policy = Policy {
            network,
            ..Policy::default()
        };
        let mut command = Command::new("program", policy);
        command.env("GIVEN", "here").env_remove("PATH");
        if !settings {
            command.without_network_settings();
        }
        (command.environment_from(inherited.clone()).into_iter())
            .map(|(key, _)| key.into_string().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(false, true), ["GIVEN", "LC_ALL"]);
    assert_eq!(keys(true, false), ["GIVEN", "LC_ALL"]);
    assert_eq!(
        keys(true, true),
        [
            "CARGO_REGISTRIES_MIRROR_INDEX",
            "GIVEN",
            "https_proxy",
            "LC_ALL"
        ]
    );
}

#[test]
fn an_unconfined_program_reaches_what_the_user_does_and_ends_when_killed() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("file.txt");
    let steps = [
        step("write", &file),
        step("read", &file),
        // Which Cargo sets for the test.
        "env CARGO_MANIFEST_DIR".into(),
    ];
    let unconfined = || Command::unconfined(std::env::current_exe().unwrap());
    assert_eq!(
        probe_with(unconfined(), &steps, &|_| panic!(
            "there's nothing to set up"
        )),
        ["write worked", "read worked", "env worked"]
    );

    let mut command = unconfined();
    command
        .args(["tests::probe", "--exact", "--nocapture", "--test-threads=1"])
        .env(PROBE, "wait -");
    let mut child = command.spawn().unwrap();
    // Its input stays open, so only killing it ends it.
    let _input = child.stdin.take();
    assert!(child.try_wait().unwrap().is_none());
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
}

#[cfg(unix)]
#[test]
fn what_a_sandboxed_program_started_ends_with_it_after_it_ends_itself() {
    use std::io::BufRead as _;

    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        ..Policy::default()
    };
    let mut command = Command::new("/bin/sh", policy);
    command.args(["-c", "sleep 60 & echo $!"]);
    let mut child = command.spawn().unwrap();
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let sleeping: libc::pid_t = line.trim().parse().unwrap();
    child.wait().unwrap();
    let ended = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        // SAFETY: a plain call, which only asks whether the process is there.
        unsafe { libc::kill(sleeping, 0) != 0 }
    });
    assert!(ended, "what it started outlived it");
}

#[cfg(windows)]
#[test]
fn a_sandboxed_program_is_seen_to_end_while_what_it_started_holds_its_output() {
    let probe = std::env::current_exe().unwrap();
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        read: vec![probe.clone()],
        ..Policy::default()
    };
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let mut command = Command::new(system.join("cmd.exe"), policy);
    // `start /b` leaves the probe running with cmd's input and output after cmd ends, waiting
    // until its input closes.
    command
        .args(["/c", "start", "/b"])
        .arg(&probe)
        .args(["tests::probe", "--exact", "--nocapture", "--test-threads=1"])
        .env(PROBE, "wait input");
    let child = command.spawn().unwrap();
    let (ended, exited) = std::sync::mpsc::channel();
    child
        .on_exit(move || {
            ended.send(()).ok();
        })
        .unwrap();
    exited
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("its end went unnoticed");
}

#[test]
fn a_linked_folder_leads_to_its_target_and_is_replaced_when_it_leads_elsewhere() {
    let root = tempfile::tempdir().unwrap();
    let (first, second) = (root.path().join("first"), root.path().join("second"));
    for (folder, text) in [(&first, "first"), (&second, "second")] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("file.txt"), text).unwrap();
    }
    let link = root.path().join("home").join("link");
    link_folder(&link, &first).unwrap();
    assert_eq!(fs::read_to_string(link.join("file.txt")).unwrap(), "first");
    link_folder(&link, &first).unwrap();
    link_folder(&link, &second).unwrap();
    assert_eq!(fs::read_to_string(link.join("file.txt")).unwrap(), "second");
    // Replacing a link leaves what it led to.
    assert_eq!(fs::read_to_string(first.join("file.txt")).unwrap(), "first");
}

#[test]
fn setting_up_a_sandbox_reports_how_far_it_has_got_only_while_there_is_work() {
    let folder = tempfile::tempdir().unwrap();
    for index in 0..2000 {
        fs::write(folder.path().join(index.to_string()), "x").unwrap();
    }
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        read: vec![folder.path().to_path_buf()],
        ..Policy::default()
    };
    let reports = || {
        let reports = std::sync::Mutex::new(Vec::new());
        let mut command = Command::new(std::env::current_exe().unwrap(), policy.clone());
        command
            .args(["tests::probe", "--exact", "--nocapture", "--test-threads=1"])
            .env(PROBE, format!("read {}", folder.path().join("0").display()));
        let mut child = command
            .spawn_reporting(&|fraction| reports.lock().unwrap().push(fraction))
            .unwrap();
        child.wait().unwrap();
        reports.into_inner().unwrap()
    };
    let first = reports();
    if cfg!(windows) {
        // Granting the folder is the work, and nothing knows how much there is until it's
        // counted.
        assert_eq!(first.first(), Some(&None), "{first:?}");
        let fractions: Vec<f32> = first[1..]
            .iter()
            .map(|fraction| fraction.unwrap())
            .collect();
        assert!(
            fractions.is_sorted()
                && fractions
                    .iter()
                    .all(|fraction| (0.0..=1.0).contains(fraction)),
            "{fractions:?}"
        );
    } else {
        assert_eq!(first, []);
    }
    assert_eq!(reports(), []);
}

#[test]
fn a_killed_program_ends() {
    let mut command = Command::new(
        std::env::current_exe().unwrap(),
        Policy {
            name: "tarkka-sandbox-test".into(),
            ..Policy::default()
        },
    );
    command
        .args(["tests::probe", "--exact", "--nocapture", "--test-threads=1"])
        .env(PROBE, "wait -");
    let mut child = command.spawn().unwrap();
    // Its input stays open, so only killing it ends it.
    let _input = child.stdin.take();
    assert!(child.try_wait().unwrap().is_none());
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
}

/// Why sandboxes that are given different things have different names.
#[cfg(windows)]
#[test]
fn a_sandboxed_program_controls_only_those_in_a_sandbox_of_its_name() {
    let policy = |name: &str| Policy {
        name: name.into(),
        ..Policy::default()
    };
    let mut command = Command::new(
        std::env::current_exe().unwrap(),
        policy("tarkka-sandbox-test"),
    );
    command
        .args(["tests::probe", "--exact", "--nocapture", "--test-threads=1"])
        .env(PROBE, "wait -");
    let mut child = command.spawn().unwrap();
    // Its input stays open, so it's there until it's killed.
    let _input = child.stdin.take();
    let steps = [format!("control {}", child.id())];
    assert_eq!(
        run_probe(policy("tarkka-sandbox-test"), &steps),
        ["control worked"]
    );
    assert_eq!(
        run_probe(policy("tarkka-sandbox-test.other"), &steps),
        ["control refused"]
    );
    child.kill().unwrap();
}

#[test]
fn a_sandboxed_program_that_may_listen_takes_connections_from_this_machine() {
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        network: true,
        listen: true,
        ..Policy::default()
    };
    let steps = ["listen 127.0.0.1:0".to_owned()];
    assert_eq!(run_probe(policy.clone(), &steps), ["listen worked"]);
    if cfg!(target_os = "macos") {
        let policy = Policy {
            listen: false,
            ..policy
        };
        assert_eq!(run_probe(policy, &steps), ["listen refused"]);
    }
}

#[test]
fn a_sandboxed_programs_errors_can_come_with_its_output() {
    let mut command = Command::new(
        std::env::current_exe().unwrap(),
        Policy {
            name: "tarkka-sandbox-test".into(),
            ..Policy::default()
        },
    );
    command
        .args(["tests::probe", "--exact", "--nocapture", "--test-threads=1"])
        .stderr(Stderr::Output)
        .env(PROBE, "complain it");
    let mut child = command.spawn().unwrap();
    let mut output = String::new();
    (child.stdout.take().unwrap())
        .read_to_string(&mut output)
        .unwrap();
    assert!(child.wait().unwrap().success());
    let at = |line: &str| {
        output
            .find(line)
            .unwrap_or_else(|| panic!("no {line} in {output}"))
    };
    assert!(at("probe: complained of it") < at("probe: complain worked"));
}

#[test]
fn a_program_that_isnt_there_fails_to_start() {
    let missing = std::env::temp_dir().join("tarkka-no-such-program");
    let command = Command::new(&missing, Policy::default());
    assert!(command.spawn().is_err());
}

/// One end of a datagram pair can be connected to another program's socket, such as journald's,
/// which a stream pair's can't. The kernel's keyrings can hold the user's secrets.
#[cfg(target_os = "linux")]
#[test]
fn a_sandboxed_program_makes_stream_socket_pairs_but_not_datagram_ones_nor_reaches_keyrings() {
    let steps = [
        "socketpair stream".to_owned(),
        "socketpair seqpacket".to_owned(),
        "socketpair datagram".to_owned(),
        // Which Unix sockets make a datagram one.
        "socketpair raw".to_owned(),
        "keyring session".to_owned(),
    ];
    for network in [false, true] {
        let policy = Policy {
            name: "tarkka-sandbox-test".into(),
            network,
            ..Policy::default()
        };
        assert_eq!(
            run_probe(policy, &steps),
            [
                "socketpair worked",
                "socketpair worked",
                "socketpair refused",
                "socketpair refused",
                "keyring refused",
            ],
            "with network {network}"
        );
    }
}

/// As Gradle's own process does on Linux, which then wouldn't stop with the build.
#[cfg(target_os = "linux")]
#[test]
fn a_program_kept_in_its_group_cannot_leave_it() {
    let steps = ["leave session".to_owned(), "leave group".to_owned()];
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        network: true,
        ..Policy::default()
    };
    assert_eq!(
        run_probe(policy.clone(), &steps),
        ["leave worked", "leave worked"]
    );
    let mut command = Command::new(std::env::current_exe().unwrap(), policy);
    command.stay_in_group();
    assert_eq!(
        probe_with(command, &steps, &|_| {}),
        ["leave refused", "leave refused"]
    );
}

/// As downloading crates needs. The name has to be looked up through the system's settings, so
/// this reaches the internet.
#[cfg(not(windows))]
#[test]
fn a_sandbox_with_network_looks_up_names() {
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        network: true,
        ..Policy::default()
    };
    let steps = ["lookup index.crates.io:443".to_owned()];
    assert_eq!(run_probe(policy, &steps), ["lookup worked"]);
}

#[test]
fn any_sandbox_reads_the_systems_files_where_it_cannot_be_kept_from_them() {
    let folder = tempfile::tempdir().unwrap();
    let own = folder.path().join("settings.xml");
    fs::write(&own, "").unwrap();
    assert!(!reads_anyway(&own));
    let system = if cfg!(windows) {
        r"C:\Windows\System32\drivers\etc\hosts"
    } else {
        "/etc/hosts"
    };
    assert_eq!(reads_anyway(Path::new(system)), !cfg!(target_os = "macos"));
}

/// Such as Cargo settings above a worktree with a secret in them, which Cargo would stop at if it
/// saw them there but couldn't read them.
#[cfg(target_os = "macos")]
#[test]
fn a_hidden_file_is_not_seen_to_be_there() {
    let root = tempfile::tempdir().unwrap();
    let hidden = root.path().join("config.toml");
    let shown = root.path().join("shown.toml");
    fs::write(&hidden, "token = \"hunter2\"").unwrap();
    fs::write(&shown, "").unwrap();
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        ..Policy::default()
    };
    let mut command = Command::new(std::env::current_exe().unwrap(), policy);
    command
        .args(["tests::probe", "--exact", "--nocapture", "--test-threads=1"])
        .env(PROBE, [step("see", &hidden), step("see", &shown)].join("|"))
        .hide(&hidden);
    let mut child = command.spawn().unwrap();
    drop(child.stdin.take());
    let mut output = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut output)
        .unwrap();
    child.wait().unwrap();
    let seen: Vec<_> = output
        .lines()
        .filter_map(|line| line.split_once("probe: "))
        .map(|(_, step)| step)
        .collect();
    assert_eq!(seen, ["see refused", "see worked"]);
}

/// Windows keeps a sandbox off the machine's own ports even with the internet, so only the other
/// systems can reach a listener here.
#[cfg(not(windows))]
#[test]
fn a_sandbox_with_network_reaches_it() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        network: true,
        ..Policy::default()
    };
    let steps = [format!("connect {}", listener.local_addr().unwrap())];
    assert_eq!(run_probe(policy, &steps), ["connect worked"]);
}

/// Such as a JDK in Program Files, which only an administrator could write a grant into, so
/// setting it up would otherwise be tried, and shown, each start.
#[cfg(windows)]
#[test]
fn a_folder_every_app_container_may_read_is_lent_without_setting_it_up() {
    let root = tempfile::tempdir().unwrap();
    let windows = std::env::var_os("SystemRoot").unwrap();
    let etc = Path::new(&windows).join(r"System32\drivers\etc");
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        read: vec![etc.clone()],
        write: Vec::new(),
        state: Some(root.path().join("state")),
        network: false,
        listen: false,
    };
    let steps = [step("read", &etc.join("hosts"))];
    // The first start grants the probe's own executable, which every start is lent.
    assert_eq!(run_probe(policy.clone(), &steps), ["read worked"]);
    let reports = std::sync::Mutex::new(Vec::new());
    let report = |fraction| reports.lock().unwrap().push(fraction);
    assert_eq!(
        run_probe_reporting(policy, &steps, &report),
        ["read worked"]
    );
    assert_eq!(reports.into_inner().unwrap(), []);
}

/// A folder with no list of who may open it lets anyone in but a sandbox. Giving it a list would
/// shut everyone else out, so it isn't lent to read, and writing to it is refused.
#[cfg(windows)]
#[test]
fn a_folder_anyone_may_open_is_left_as_it_is() {
    use std::os::windows::ffi::OsStrExt as _;

    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        Security::{
            Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW},
            DACL_SECURITY_INFORMATION,
        },
    };

    let root = tempfile::tempdir().unwrap();
    let open = root.path().join("open");
    fs::create_dir(&open).unwrap();
    let name: Vec<u16> = open.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the name ends in nul, and no list is a null DACL.
    let set = unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    assert_eq!(set, ERROR_SUCCESS);
    let read = Policy {
        name: "tarkka-sandbox-test".into(),
        read: vec![open.clone()],
        write: Vec::new(),
        state: Some(root.path().join("state")),
        network: false,
        listen: false,
    };
    let mut command = Command::new(std::env::current_exe().unwrap(), read);
    command.args(["tests::probe", "--exact"]);
    let mut child = command.spawn().unwrap();
    assert_eq!(child.unreadable(), std::slice::from_ref(&open));
    child.kill().unwrap();
    let write = Policy {
        name: "tarkka-sandbox-test".into(),
        read: Vec::new(),
        write: vec![open.clone()],
        state: Some(root.path().join("state")),
        network: false,
        listen: false,
    };
    assert!(
        Command::new(std::env::current_exe().unwrap(), write)
            .spawn()
            .is_err()
    );
    // Neither shut anyone out.
    fs::write(open.join("mine.txt"), "mine").unwrap();
    assert_eq!(fs::read_dir(&open).unwrap().count(), 1);
}

/// Such as the copy of a worktree's lockfile, written where no sandbox may change it, then moved
/// into a folder that was lent to one at an earlier start.
#[test]
fn a_file_placed_in_a_lent_folder_is_used_as_one_made_there() {
    let root = tempfile::tempdir().unwrap();
    let lent = root.path().join("lent");
    let staging = root.path().join("staging");
    fs::create_dir_all(&lent).unwrap();
    fs::create_dir_all(&staging).unwrap();
    let policy = Policy {
        name: "tarkka-sandbox-test".into(),
        read: Vec::new(),
        write: vec![lent.clone()],
        state: Some(root.path().join("state")),
        network: false,
        listen: false,
    };
    let placed = lent.join("Cargo.lock");
    let steps = [step("read", &placed), step("write", &placed)];
    assert_eq!(
        run_probe(policy.clone(), &steps),
        ["read refused", "write worked"]
    );
    fs::write(staging.join("Cargo.lock"), "copied").unwrap();
    place_file(&staging.join("Cargo.lock"), &placed).unwrap();
    assert_eq!(fs::read_to_string(&placed).unwrap(), "copied");
    assert_eq!(run_probe(policy, &steps), ["read worked", "write worked"]);
}
