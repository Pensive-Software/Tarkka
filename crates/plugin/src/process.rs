//! Each plugin server runs in a process of its own, a plugin host, which Tarkka talks to over its
//! standard input and output and stops by killing it.
//!
//! Killing is the only way to stop a plugin that never ends its call, or every thread of one
//! that started threads, without Wasmtime's epoch checks, which made a large plugin about 1.5
//! times slower. A plugin that crashes its host, or runs out of memory, takes only that process
//! with it.
//!
//! The host runs in a sandbox of its own, which can read only the plugin's module and the folders
//! it mounts, change only its writable mounts and its compiled modules, and reach no network.
//! Wasmtime keeps the plugin to its mounts, and the sandbox keeps the host to them too, should a
//! plugin ever get out of Wasmtime.
//!
//! The host is Tarkka's own executable, started with [`HOST_FLAG`]. It writes [`MAGIC`] first,
//! then each side writes frames: a header, encoded with postcard, and the bytes it carries,
//! each after its length as a little-endian `u32`. Requests and replies cross as the plugin
//! encoded them, and Tarkka decodes and checks each reply itself.

use std::{
    collections::HashMap,
    ffi::OsString,
    io::{self, BufReader, BufWriter, PipeWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
};

use anyhow::{Context as _, Result, anyhow, bail};
use plugin_protocol::{Call, FileError, LogLevel, calls, decode, encode, host};
use sandbox::{Child, Policy};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    language::Shared,
    wasm::{self, Sandbox, THREAD_STACK},
};

/// The argument that starts Tarkka as a plugin host.
pub const HOST_FLAG: &str = "--plugin-host";
/// What a host writes before its first frame, so whatever printed before it is skipped.
const MAGIC: &[u8] = b"\0tarkka plugin host 1\0";
/// The most a host can print before [`MAGIC`].
const MAX_PREAMBLE: usize = 64 << 10;

/// How Tarkka starts a plugin host.
#[derive(Clone, Debug)]
pub struct HostCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
}

impl HostCommand {
    /// This executable, started with [`HOST_FLAG`], which its `main` passes to [`run_host`].
    pub fn this_executable() -> Result<Self> {
        Ok(Self {
            program: std::env::current_exe().context("Couldn't find Tarkka's executable")?,
            args: vec![HOST_FLAG.into()],
            env: Vec::new(),
        })
    }
}

/// What Tarkka writes to a host.
#[derive(Serialize, Deserialize)]
enum ToHost {
    /// Start the plugin. The first frame, and only the first.
    Launch(Launch),
    /// Make the call the frame's bytes encode.
    Call,
    /// Tarkka's answer to the plugin's request `id`.
    HostReply { id: u64 },
}

#[derive(Serialize, Deserialize)]
struct Launch {
    module: PathBuf,
    /// Where compiled modules are kept between runs, if anywhere.
    compiled: Option<PathBuf>,
    sandbox: Sandbox,
}

/// What a host writes to Tarkka.
#[derive(Serialize, Deserialize)]
enum FromHost {
    /// The plugin started, and the host is waiting for calls.
    Launched,
    /// The reply to the last call, in the frame's bytes.
    Reply,
    /// The plugin asks something of Tarkka, encoded in the frame's bytes.
    HostCall { id: u64 },
    /// The plugin failed, so the host is ending.
    Failed(String),
}

fn write_frame(writer: &mut impl Write, header: &impl Serialize, bytes: &[u8]) -> io::Result<()> {
    let header = encode(header);
    for part in [&header[..], bytes] {
        let len = u32::try_from(part.len()).map_err(io::Error::other)?;
        writer.write_all(&len.to_le_bytes())?;
        writer.write_all(part)?;
    }
    writer.flush()
}

fn read_part(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0; 4];
    reader.read_exact(&mut len)?;
    let mut part = vec![0; u32::from_le_bytes(len) as usize];
    reader.read_exact(&mut part)?;
    Ok(part)
}

fn read_frame<H: DeserializeOwned>(reader: &mut impl Read) -> io::Result<(H, Vec<u8>)> {
    let header = decode(&read_part(reader)?).map_err(io::Error::other)?;
    Ok((header, read_part(reader)?))
}

/// Locks `mutex`, whatever a thread that panicked holding it left.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs this process as a plugin host, over standard input and output, until Tarkka closes its
/// input or the plugin fails. Returns the exit code.
pub fn run_host() -> i32 {
    // A panic in the host is the plugin's end, not a thread's.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        std::process::exit(101);
    }));
    let output = Arc::new(Mutex::new(BufWriter::new(io::stdout())));
    {
        let mut output = lock(&output);
        if output
            .write_all(MAGIC)
            .and_then(|()| output.flush())
            .is_err()
        {
            return 1;
        }
    }
    let fail = {
        let output = output.clone();
        move |reason: String| -> ! {
            write_frame(&mut *lock(&output), &FromHost::Failed(reason), &[]).ok();
            std::process::exit(1)
        }
    };
    let waiting: Arc<Mutex<HashMap<u64, mpsc::Sender<Vec<u8>>>>> = Arc::default();
    let (calls, received) = mpsc::channel();
    {
        let waiting = waiting.clone();
        thread::Builder::new()
            .name("plugin host input".into())
            .spawn(move || {
                let mut input = BufReader::new(io::stdin());
                loop {
                    match read_frame::<ToHost>(&mut input) {
                        Ok((ToHost::HostReply { id }, reply)) => {
                            if let Some(waiter) = lock(&waiting).remove(&id) {
                                waiter.send(reply).ok();
                            }
                        }
                        Ok((frame, bytes)) => {
                            if calls.send((frame, bytes)).is_err() {
                                break;
                            }
                        }
                        // Tarkka closed it, or stopped.
                        Err(_) => std::process::exit(0),
                    }
                }
            })
            .expect("the host's input thread starts");
    }
    let next_id = Arc::new(AtomicU64::new(0));
    let host_calls: wasm::HostCalls = {
        let output = output.clone();
        Arc::new(move |request: Vec<u8>| {
            let id = next_id.fetch_add(1, Ordering::Relaxed);
            let (answer, answered) = mpsc::channel();
            lock(&waiting).insert(id, answer);
            write_frame(&mut *lock(&output), &FromHost::HostCall { id }, &request)?;
            answered.recv().map_err(|_| anyhow!("Tarkka didn't answer"))
        })
    };
    let failed: wasm::Failed = {
        let fail = fail.clone();
        Arc::new(move |reason| fail(reason))
    };
    // The plugin's calls run on a thread with a stack as large as its own threads'.
    let serve = thread::Builder::new()
        .name("plugin host".into())
        .stack_size(THREAD_STACK)
        .spawn(move || {
            let Ok((ToHost::Launch(launch), _)) = received.recv() else {
                fail("Tarkka didn't say which plugin to start".into());
            };
            let mut instance = match wasm::instantiate(
                &launch.module,
                launch.compiled.as_deref(),
                launch.sandbox,
                host_calls,
                failed,
            ) {
                Ok(instance) => instance,
                Err(error) => fail(format!("{error:#}")),
            };
            if write_frame(&mut *lock(&output), &FromHost::Launched, &[]).is_err() {
                std::process::exit(0);
            }
            while let Ok((frame, request)) = received.recv() {
                let ToHost::Call = frame else {
                    fail("Tarkka sent something other than a call".into());
                };
                match instance.call(&request) {
                    Ok(reply) => {
                        if write_frame(&mut *lock(&output), &FromHost::Reply, &reply).is_err() {
                            std::process::exit(0);
                        }
                    }
                    Err(error) => fail(format!("{error:#}")),
                }
            }
            std::process::exit(0)
        });
    match serve.map(|serve| serve.join()) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

/// What [`start`] starts.
pub(crate) struct Start<'a> {
    pub host: &'a HostCommand,
    /// The plugin's ID, which names its sandbox.
    pub id: &'a str,
    /// The plugin's name, for its log.
    pub name: &'a str,
    pub module: &'a Path,
    pub sandbox: Sandbox,
    /// Where compiled modules are kept between runs, if anywhere.
    pub compiled: Option<PathBuf>,
    /// Where Tarkka keeps what it set up for sandboxes, if anywhere.
    pub sandbox_state: Option<PathBuf>,
    /// The language server session it serves, which its events go to.
    pub language: Option<Arc<Shared>>,
    /// Called once if the plugin fails outside a call, as when one of its threads traps, with
    /// why.
    pub failed: Box<dyn Fn(String) + Send + Sync>,
}

/// A plugin running in a host, called from one thread.
pub(crate) struct Instance {
    input: Arc<Mutex<PipeWriter>>,
    replies: mpsc::Receiver<Vec<u8>>,
    process: Arc<Process>,
}

/// What a plugin's [`Instance`], [`Stop`] and the thread reading its host share.
struct Process {
    child: Mutex<Child>,
    /// Set when Tarkka stops it, so its ending isn't a failure.
    stopping: AtomicBool,
    /// Why it failed, once it did.
    failure: Mutex<Option<String>>,
}

/// Kills a plugin's host, ending every call and thread.
#[derive(Clone)]
pub(crate) struct Stop {
    process: Arc<Process>,
}

/// Starts a host for a plugin, as `start` says, and starts the plugin in it.
pub(crate) fn start(start: Start<'_>) -> Result<(Instance, Stop)> {
    let mut command = sandbox::Command::new(&start.host.program, policy(&start));
    command
        .args(&start.host.args)
        .stderr(sandbox::Stderr::Inherit);
    for (key, value) in &start.host.env {
        command.env(key, value);
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("Couldn't start a process for {}", start.name))?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        bail!("the process for {} has no input or output", start.name);
    };
    let process = Arc::new(Process {
        child: Mutex::new(child),
        stopping: AtomicBool::new(false),
        failure: Mutex::new(None),
    });
    let stop = Stop {
        process: process.clone(),
    };
    let input = Arc::new(Mutex::new(input));
    let mut output = BufReader::new(output);
    let launched = (|| -> Result<()> {
        skip_preamble(&mut output)?;
        let launch = ToHost::Launch(Launch {
            module: start.module.to_path_buf(),
            compiled: start.compiled,
            sandbox: start.sandbox,
        });
        write_frame(&mut *lock(&input), &launch, &[])?;
        Ok(())
    })();
    if let Err(error) = launched {
        stop.stop();
        return Err(error.context(format!("{}'s process didn't start", start.name)));
    }
    let (replies, received) = mpsc::channel();
    let reader = Reader {
        name: start.name.to_owned(),
        language: start.language,
        failed: start.failed,
        input: input.clone(),
        process: process.clone(),
        replies,
    };
    thread::Builder::new()
        .name(format!("{} plugin output", start.name))
        .spawn(move || reader.run(output))?;
    let instance = Instance {
        input,
        replies: received,
        process,
    };
    // The first reply says it launched.
    if instance.replies.recv().is_err() {
        let reason = instance.failure();
        stop.stop();
        bail!(
            "{} isn't a Tarkka plugin, or couldn't start: {}",
            start.name,
            reason.unwrap_or_else(|| "its process ended".into())
        );
    }
    Ok((instance, stop))
}

/// What a plugin's host may reach: its module, its mounts, and its compiled modules.
fn policy(start: &Start<'_>) -> Policy {
    let mut policy = Policy {
        name: format!("plugin.{}", start.id),
        read: vec![start.module.to_path_buf()],
        write: start.compiled.iter().cloned().collect(),
        state: start.sandbox_state.clone(),
        network: false,
    };
    for mount in &start.sandbox.mounts {
        let paths = if mount.writable {
            &mut policy.write
        } else {
            &mut policy.read
        };
        paths.push(mount.host.clone());
    }
    policy
}

/// Reads past whatever the host printed before [`MAGIC`].
fn skip_preamble(output: &mut impl Read) -> Result<()> {
    let mut seen = Vec::new();
    let mut byte = [0];
    while !seen.ends_with(MAGIC) {
        if seen.len() > MAX_PREAMBLE {
            bail!("it isn't a plugin host");
        }
        output
            .read_exact(&mut byte)
            .context("it ended before it started")?;
        seen.push(byte[0]);
    }
    Ok(())
}

/// Reads what a host writes, answering the plugin's requests, until it ends.
struct Reader {
    name: String,
    language: Option<Arc<Shared>>,
    failed: Box<dyn Fn(String) + Send + Sync>,
    input: Arc<Mutex<PipeWriter>>,
    process: Arc<Process>,
    replies: mpsc::Sender<Vec<u8>>,
}

impl Reader {
    fn run(self, mut output: impl Read) {
        let reason = loop {
            match read_frame::<FromHost>(&mut output) {
                Ok((FromHost::Launched | FromHost::Reply, reply)) => {
                    self.replies.send(reply).ok();
                }
                Ok((FromHost::HostCall { id }, request)) => {
                    let answer = match decode::<host::Request>(&request) {
                        Ok(request) => request.answer(&mut HostCalls { reader: &self }),
                        Err(error) => {
                            break format!("it asked for something Tarkka couldn't read: {error}");
                        }
                    };
                    let header = ToHost::HostReply { id };
                    if write_frame(&mut *lock(&self.input), &header, &answer).is_err() {
                        break "its process ended".to_owned();
                    }
                }
                Ok((FromHost::Failed(reason), _)) => break reason,
                Err(_) => break "its process ended".to_owned(),
            }
        };
        if self.process.stopping.load(Ordering::Acquire) {
            return;
        }
        lock(&self.process.failure).get_or_insert(reason.clone());
        (self.failed)(reason);
        // Dropping `replies` ends a call waiting on it.
    }
}

/// Answers what a plugin asks of Tarkka.
struct HostCalls<'a> {
    reader: &'a Reader,
}

impl host::Handler for HostCalls<'_> {
    fn log(&mut self, call: host::Log) {
        let level = match call.level {
            LogLevel::Error => "error",
            LogLevel::Warning => "warning",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
        };
        eprintln!("{} {level}: {}", self.reader.name, call.message);
    }

    fn publish_diagnostics(&mut self, call: host::PublishDiagnostics) {
        if let Some(language) = &self.reader.language {
            language.publish_diagnostics(call);
        }
    }

    fn refresh(&mut self, _: host::Refresh) {
        if let Some(language) = &self.reader.language {
            language.refresh();
        }
    }

    fn progress(&mut self, call: host::Progress) {
        if let Some(language) = &self.reader.language {
            let progress = model::ServerProgress {
                title: call.title,
                message: call.message,
                fraction: call.fraction,
            };
            language.progress(call.id, Some(progress));
        }
    }

    fn progress_end(&mut self, call: host::ProgressEnd) {
        if let Some(language) = &self.reader.language {
            language.progress(call.id, None);
        }
    }

    // The host answers these itself, where the plugin's folders are, so they never get here.

    fn list_files(&mut self, _: host::ListFiles) -> Result<Vec<String>, FileError> {
        Err(FileError::Refused)
    }

    fn read_files(&mut self, call: host::ReadFiles) -> Vec<Result<Vec<u8>, FileError>> {
        vec![Err(FileError::Refused); call.paths.len()]
    }
}

impl Instance {
    /// Makes `call`. An error means the plugin failed, or answered with something Tarkka can't
    /// read, after which it can't be used.
    pub fn call<C: Call + Into<calls::Request>>(&mut self, call: C) -> Result<C::Reply> {
        let request = encode(&call.into());
        if write_frame(&mut *lock(&self.input), &ToHost::Call, &request).is_err() {
            return Err(self.ended());
        }
        let reply = self.replies.recv().map_err(|_| self.ended())?;
        decode(&reply).context("it answered with something Tarkka couldn't read")
    }

    /// Why the plugin failed, once it did.
    pub fn failure(&self) -> Option<String> {
        lock(&self.process.failure).clone()
    }

    fn ended(&self) -> anyhow::Error {
        anyhow!(
            "{}",
            self.failure()
                .unwrap_or_else(|| "its process ended".to_owned())
        )
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        Stop {
            process: self.process.clone(),
        }
        .stop();
    }
}

impl Stop {
    /// Kills the plugin's host, ending its calls in progress and its threads.
    pub fn stop(&self) {
        self.process.stopping.store(true, Ordering::Release);
        let mut child = lock(&self.process.child);
        child.kill().ok();
        // Collects it, so it doesn't linger as a zombie.
        child.wait().ok();
    }
}

#[cfg(test)]
mod tests {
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
            })
            .unwrap()
            .unwrap();
        assert_eq!(server, ServerId(0));
        let document = instance
            .call(calls::Open {
                server,
                path: "a.rs".into(),
                language: "rust".into(),
                text: "idle-thread".into(),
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
        let (mut instance, stop) = start(Start {
            host: &host(),
            id: "test-plugin",
            name: "test-plugin",
            module: &module,
            sandbox: Sandbox::default(),
            compiled: None,
            sandbox_state: None,
            language: None,
            failed: Box::new(|_| {}),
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
}
