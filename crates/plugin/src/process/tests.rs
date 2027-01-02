use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use plugin_protocol::{DocumentId, ServerId};

use super::*;
use crate::fixtures::{host_command, test_module};

fn host() -> HostCommand {
    host_command("fixtures::plugin_host")
}

/// Starts the test plugin and leaves a thread of its waiting forever, as an idle pool's do.
fn start_idle_thread(instance: &mut Instance) {
    let server = instance
        .call(calls::Start {
            id: "test-server".into(),
            options: Vec::new(),
            threads: 1,
            folders: Vec::new(),
            folders_off: Vec::new(),
            permissions: Vec::new(),
        })
        .unwrap()
        .unwrap();
    assert_eq!(server, ServerId(0));
    let document = instance
        .call(calls::Open {
            server,
            file: plugin_protocol::FileRef::Worktree("a.rs".into()),
            language: "rust".into(),
            text: "idle-thread".into(),
            revision: 0,
        })
        .unwrap()
        .unwrap();
    assert_eq!(document, DocumentId(0));
    let hover = instance
        .call(calls::Hover {
            document,
            offset: 0,
        })
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(hover.markdown, "started");
}

/// Waits for `ended` to say a host ended, for a while.
fn wait_for_end(mut ended: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ended() {
        assert!(Instant::now() < deadline, "the host never ended");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn stopping_ends_the_host_and_its_threads() {
    let module = test_module();
    let Started {
        mut instance, stop, ..
    } = start(Start {
        host: &host(),
        id: "test-plugin",
        name: "test-plugin",
        module: &module,
        sandboxed: true,
        sandbox: Sandbox::default(),
        compiled: None,
        sandbox_state: None,
        language: None,
        failed: Box::new(|_| {}),
        abandoned: Abandon::default(),
        downloads: Downloads::none(),
        builds: Builds::default(),
    })
    .unwrap();
    start_idle_thread(&mut instance);
    stop.stop();
    wait_for_end(|| lock(&instance.process.child).try_wait().unwrap().is_some());
    // Being stopped isn't failing.
    assert_eq!(instance.failure(), None);
    assert!(
        instance
            .call(calls::Work {
                server: ServerId(0)
            })
            .is_err()
    );
}

#[test]
fn a_host_ends_when_tarkka_goes_away() {
    let host = host();
    let mut child = Command::new(&host.program)
        .args(&host.args)
        .envs(host.env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    skip_preamble(&mut output).unwrap();
    let launch = ToHost::Launch(Launch {
        module: test_module(),
        compiled: None,
        sandbox: Sandbox::default(),
    });
    write_frame(&mut input, &launch, &[]).unwrap();
    assert!(matches!(
        read_frame(&mut output).unwrap(),
        (FromHost::Launched, _)
    ));
    let start = encode(&calls::Request::from(calls::Start {
        id: "test-server".into(),
        options: Vec::new(),
        threads: 1,
        folders: Vec::new(),
        folders_off: Vec::new(),
        permissions: Vec::new(),
    }));
    write_frame(&mut input, &ToHost::Call, &start).unwrap();
    // It logs as it starts, which Tarkka answers.
    let (FromHost::HostCall { id }, _) = read_frame(&mut output).unwrap() else {
        panic!("it didn't log");
    };
    write_frame(&mut input, &ToHost::HostReply { id }, &[]).unwrap();
    assert!(matches!(
        read_frame(&mut output).unwrap(),
        (FromHost::Reply, _)
    ));

    drop(input);
    wait_for_end(|| child.try_wait().unwrap().is_some());
}

#[test]
fn a_frame_longer_than_tarkka_reads_is_refused_before_its_bytes_are_set_aside() {
    let mut frame = (u32::MAX).to_le_bytes().to_vec();
    frame.extend_from_slice(b"short");
    let error = read_part(&mut frame.as_slice()).unwrap_err();
    assert!(
        error.to_string().contains("more than Tarkka reads"),
        "{error}"
    );
    // One that says it's longer than what follows ends early.
    let mut frame = 10_u32.to_le_bytes().to_vec();
    frame.extend_from_slice(b"short");
    let error = read_part(&mut frame.as_slice()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
}
