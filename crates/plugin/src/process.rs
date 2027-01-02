//! Each plugin server runs in a process of its own, a plugin host, which Tarkka talks to over its
//! standard input and output and stops by killing it.
//!
//! Killing is the only way to stop a plugin that never ends its call, or every thread of one
//! that started threads, without Wasmtime's epoch checks, which made a large plugin about 1.5
//! times slower. A plugin that crashes its host, or runs out of memory, takes only that process
//! with it.
//!
//! Wasmtime keeps the plugin to its mounts. The host of a plugin the user hasn't trusted, and any
//! that reads a pull request, also runs in a sandbox of its own, should a plugin ever get out of
//! Wasmtime, or what it reads get it out. That can read only the plugin's module and the folders it
//! mounts, change only its writable mounts and its compiled modules, and reach no network.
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
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow, bail};
use plugin_protocol::{
    BuildError, Call, DownloadError, FileError, LogLevel, calls, decode, encode, host,
};
use sandbox::{Child, Policy};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    build::{BuildCall, Builds, Mirror, STOPPED},
    download::Downloads,
    language::Shared,
    wasm::{self, Sandbox, THREAD_STACK},
};

/// The argument that starts Tarkka as a plugin host.
pub const HOST_FLAG: &str = "--plugin-host";
/// What a host writes before its first frame, so whatever printed before it is skipped.
const MAGIC: &[u8] = b"\0tarkka plugin host 1\0";
/// The most a host can print before [`MAGIC`].
const MAX_PREAMBLE: usize = 64 << 10;
/// The most a frame's header or bytes can be. A plugin reads files a few hundred at a time, so
/// this is far more than a reply needs, and a host can't make Tarkka set aside 4 GiB at once.
const MAX_PART: usize = 256 << 20;
/// The largest file a plugin's server is given, well within [`MAX_PART`] with the rest of its
/// call.
pub(crate) const MAX_TEXT: usize = MAX_PART / 2;
/// The most a plugin downloads in one call, well within [`MAX_PART`] with how the reply is
/// written.
const MAX_DOWNLOADED: u64 = MAX_PART as u64 / 4 * 3;
/// How long a host's output has to end after its process does, before Tarkka stops waiting for
/// it, as another program may hold its pipe open.
const OUTPUT_ENDS: Duration = Duration::from_secs(1);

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
    /// Copy a worktree for its builds, rather than start a plugin. The first frame, and the only
    /// one, which a [`FromHost::Reply`] answers.
    Mirror(Mirror),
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

/// Frames for a host's input, which a thread of its own writes, so a call never waits on a host
/// that ended while another program holds its input open, which on Windows one may.
type Frames = mpsc::Sender<(ToHost, Vec<u8>)>;

/// Writes the frames sent to it to `input`, until every sender is dropped or a write fails.
fn write_frames(name: &str, mut input: PipeWriter) -> io::Result<Frames> {
    let (frames, received) = mpsc::channel::<(ToHost, Vec<u8>)>();
    thread::Builder::new()
        .name(format!("{name} plugin input"))
        .spawn(move || {
            for (header, bytes) in received {
                if write_frame(&mut input, &header, &bytes).is_err() {
                    break;
                }
            }
        })?;
    Ok(frames)
}

fn read_part(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0; 4];
    reader.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_PART {
        return Err(io::Error::other(format!(
            "it sent {len} bytes at once, more than Tarkka reads"
        )));
    }
    // Grows as the bytes arrive, rather than set aside all of them first.
    let mut part = Vec::new();
    reader.take(len as u64).read_to_end(&mut part)?;
    if part.len() < len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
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
        let (waiting, fail) = (waiting.clone(), fail.clone());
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
                        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                            std::process::exit(0)
                        }
                        Err(error) => fail(format!("Tarkka sent what it couldn't read: {error}")),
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
            let launch = match received.recv() {
                Ok((ToHost::Launch(launch), _)) => launch,
                Ok((ToHost::Mirror(mirror), _)) => {
                    if let Err(error) = mirror.copy() {
                        fail(format!("{error:#}"));
                    }
                    write_frame(&mut *lock(&output), &FromHost::Reply, &[]).ok();
                    std::process::exit(0)
                }
                _ => fail("Tarkka didn't say which plugin to start".into()),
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
    /// Whether the host runs in a sandbox of its own, beside Wasmtime's.
    pub sandboxed: bool,
    /// Where compiled modules are kept between runs, if anywhere.
    pub compiled: Option<PathBuf>,
    /// Where Tarkka keeps what it set up for sandboxes, if anywhere.
    pub sandbox_state: Option<PathBuf>,
    /// The language server session it serves, which its events go to.
    pub language: Option<Arc<Shared>>,
    /// Called once if the plugin fails outside a call, as when one of its threads traps, with
    /// why.
    pub failed: Box<dyn Fn(String) + Send + Sync>,
    /// Stops the host if whoever waits for it stops waiting.
    pub abandoned: Abandon,
    /// Whether it may download files, and how.
    pub downloads: Downloads,
    /// Whether it may run the worktree's build, and how.
    pub builds: Builds,
}

/// Lets whoever waits for a plugin to start stop its host, should they stop waiting, as a plugin
/// that never finishes starting would otherwise run until Tarkka quits.
#[derive(Clone, Default)]
pub(crate) struct Abandon(Arc<Mutex<Abandoned>>);

#[derive(Default)]
struct Abandoned {
    /// Set once nothing waits for it.
    abandoned: bool,
    /// Its host, once it has one.
    stop: Option<Stop>,
}

impl Abandon {
    /// Keeps `stop` until the host has started, or stops it now if nothing waits for it.
    fn hold(&self, stop: &Stop) {
        let mut state = lock(&self.0);
        if state.abandoned {
            stop.stop();
        } else {
            state.stop = Some(stop.clone());
        }
    }

    /// Stops keeping the host, as it started, or failed to.
    pub fn release(&self) {
        lock(&self.0).stop = None;
    }

    /// What stops the host when it's dropped, unless the host is [`Waiting::over`] first.
    pub fn waiting(&self) -> Waiting {
        Waiting(Some(self.clone()))
    }
}

/// Stops a plugin's host when it's dropped while it's still starting.
pub(crate) struct Waiting(Option<Abandon>);

impl Waiting {
    /// The wait ended, with the host started or failed.
    pub fn over(mut self) {
        self.0 = None;
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(abandon) = self.0.take() {
            let mut state = lock(&abandon.0);
            state.abandoned = true;
            if let Some(stop) = state.stop.take() {
                stop.stop();
            }
        }
    }
}

/// A plugin running in a host, called from one thread.
pub(crate) struct Instance {
    input: Frames,
    /// Each reply, or `None` once the host has ended.
    replies: mpsc::Receiver<Option<Vec<u8>>>,
    process: Arc<Process>,
}

/// What a plugin's [`Instance`], [`Stop`] and the thread reading its host share.
struct Process {
    child: Mutex<Child>,
    /// Set when Tarkka stops it, so its ending isn't a failure.
    stopping: AtomicBool,
    /// Why it failed, once it did.
    failure: Mutex<Option<String>>,
    /// Told why it failed, once.
    failed: Box<dyn Fn(String) + Send + Sync>,
}

impl Process {
    /// Whether Tarkka stopped it or it failed, so nothing it asked for is wanted any more.
    fn is_over(&self) -> bool {
        self.stopping.load(Ordering::Acquire) || lock(&self.failure).is_some()
    }

    /// Records that the host ended for `reason`, and says so, unless Tarkka stopped it or it was
    /// said already.
    fn ended(&self, reason: String) {
        if self.stopping.load(Ordering::Acquire) {
            return;
        }
        {
            let mut failure = lock(&self.failure);
            if failure.is_some() {
                return;
            }
            *failure = Some(reason.clone());
        }
        (self.failed)(reason);
    }
}

/// A plugin's host that has started, and the plugin in it.
pub(crate) struct Started {
    pub instance: Instance,
    pub stop: Stop,
    /// Where the plugin would have seen the folders lent to it that its host can't read, which
    /// it isn't lent.
    pub left_out: Vec<String>,
}

/// Kills a plugin's host, ending every call and thread.
#[derive(Clone)]
pub(crate) struct Stop {
    process: Arc<Process>,
}

/// Runs `host`, in a sandbox if there's a `policy` for one.
fn command(host: &HostCommand, policy: Option<Policy>) -> sandbox::Command {
    let mut command = match policy {
        Some(policy) => sandbox::Command::new(&host.program, policy),
        None => sandbox::Command::unconfined(&host.program),
    };
    command.args(&host.args).stderr(sandbox::Stderr::Inherit);
    for (key, value) in &host.env {
        command.env(key, value);
    }
    command
}

/// Starts a host for a plugin, as `start` says, and starts the plugin in it.
pub(crate) fn start(mut start: Start<'_>) -> Result<Started> {
    let command = command(start.host, start.sandboxed.then(|| policy(&start)));
    let setup = start.language.as_ref().map(|language| language.setup());
    let report = |fraction| {
        if let Some(setup) = &setup {
            setup.report(fraction);
        }
    };
    let mut child = command
        .spawn_reporting(&report)
        .with_context(|| format!("Couldn't start a process for {}", start.name))?;
    drop(setup);
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        bail!("the process for {} has no input or output", start.name);
    };
    // Such as a JDK only an administrator may let a sandbox read on Windows.
    let mut left_out = Vec::new();
    start.sandbox.mounts.retain(|mount| {
        let unreadable = !mount.writable && child.unreadable().contains(&mount.host);
        if unreadable {
            left_out.push(mount.guest.clone());
        }
        !unreadable
    });
    let (replies, received) = mpsc::channel();
    let (reading, read) = mpsc::channel::<()>();
    let process = Arc::new(Process {
        child: Mutex::new(child),
        stopping: AtomicBool::new(false),
        failure: Mutex::new(None),
        failed: start.failed,
    });
    let watched = lock(&process.child).on_exit({
        let (process, replies) = (process.clone(), replies.clone());
        move || {
            // Its output ends soon after, with whatever it said last, unless something else
            // holds its pipe.
            if read.recv_timeout(OUTPUT_ENDS) == Err(mpsc::RecvTimeoutError::Timeout) {
                process.ended("its process ended".into());
                replies.send(None).ok();
            }
        }
    });
    let stop = Stop {
        process: process.clone(),
    };
    start.abandoned.hold(&stop);
    let mut output = BufReader::new(output);
    let launched = (|| -> Result<Frames> {
        skip_preamble(&mut output)?;
        let launch = ToHost::Launch(Launch {
            module: start.module.to_path_buf(),
            compiled: start.compiled,
            sandbox: start.sandbox,
        });
        let input = write_frames(start.name, input)?;
        input
            .send((launch, Vec::new()))
            .map_err(|_| anyhow!("its input closed"))?;
        Ok(input)
    })();
    let input = match watched.map_err(anyhow::Error::from).and(launched) {
        Ok(input) => input,
        Err(error) => {
            stop.stop();
            return Err(error.context(format!("{}'s process didn't start", start.name)));
        }
    };
    let reader = Reader {
        name: start.name.to_owned(),
        downloads: start.downloads,
        builds: start.builds,
        language: start.language,
        input: input.clone(),
        process: process.clone(),
        replies,
        _reading: reading,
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
    if !matches!(instance.replies.recv(), Ok(Some(_))) {
        let reason = instance.failure();
        stop.stop();
        bail!(
            "{} isn't a Tarkka plugin, or couldn't start: {}",
            start.name,
            reason.unwrap_or_else(|| "its process ended".into())
        );
    }
    Ok(Started {
        instance,
        stop,
        left_out,
    })
}

/// What a sandboxed host may reach: its module, its mounts, and its compiled modules.
fn policy(start: &Start<'_>) -> Policy {
    let mut policy = Policy {
        name: format!("plugin.{}", start.id),
        read: vec![start.module.to_path_buf()],
        write: start.compiled.iter().cloned().collect(),
        state: start.sandbox_state.clone(),
        network: false,
        listen: false,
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

/// How often what's waited for is checked for not being wanted any more.
const CHECK: Duration = Duration::from_millis(100);

/// How waiting for something ended.
pub(crate) enum Waited<T> {
    Got(T),
    /// It isn't wanted any more.
    Cancelled,
    /// Nothing is left to send it.
    Ended,
}

/// Waits for what `receiver` gets, until `cancelled` says it isn't wanted any more.
pub(crate) fn wait_for<T>(receiver: &mpsc::Receiver<T>, cancelled: &dyn Fn() -> bool) -> Waited<T> {
    loop {
        match receiver.recv_timeout(CHECK) {
            Ok(got) => return Waited::Got(got),
            Err(mpsc::RecvTimeoutError::Timeout) if cancelled() => return Waited::Cancelled,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Waited::Ended,
        }
    }
}

/// Has a host, in a sandbox if there's a `policy` for one, copy a worktree as `mirror` says, or
/// stops it once `cancelled` says to.
pub(crate) fn mirror(
    host: &HostCommand,
    policy: Option<Policy>,
    mirror: Mirror,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let mut child = command(host, policy).spawn()?;
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        bail!("the process has no input or output");
    };
    let (answer, answered) = mpsc::channel();
    let copy = move || {
        let mut output = BufReader::new(output);
        skip_preamble(&mut output)?;
        write_frame(&mut input, &ToHost::Mirror(mirror), &[])?;
        match read_frame(&mut output)? {
            (FromHost::Reply, _) => Ok(()),
            (FromHost::Failed(reason), _) => bail!(reason),
            _ => bail!("the process answered something else"),
        }
    };
    thread::Builder::new()
        .name("plugin copy".into())
        .spawn(move || answer.send(copy()).ok())?;
    // Dropping the process as this returns stops it, which ends the thread too.
    match wait_for(&answered, cancelled) {
        Waited::Got(copied) => copied,
        Waited::Cancelled => bail!(STOPPED),
        Waited::Ended => bail!("the process stopped answering"),
    }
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
    downloads: Downloads,
    builds: Builds,
    language: Option<Arc<Shared>>,
    input: Frames,
    process: Arc<Process>,
    replies: mpsc::Sender<Option<Vec<u8>>>,
    /// Dropped as it ends, which tells the thread waiting for the process to end.
    _reading: mpsc::Sender<()>,
}

impl Reader {
    fn run(self, mut output: impl Read) {
        let reason = loop {
            match read_frame::<FromHost>(&mut output) {
                Ok((FromHost::Launched | FromHost::Reply, reply)) => {
                    self.replies.send(Some(reply)).ok();
                }
                Ok((FromHost::HostCall { id }, request)) => {
                    let answer = match decode::<host::Request>(&request) {
                        // Downloads take a while, and the plugin's other calls go on meanwhile.
                        Ok(host::Request::Download(call)) => {
                            self.download(id, call.urls);
                            continue;
                        }
                        Ok(host::Request::RunGradle(call)) => {
                            self.build(id, BuildCall::Gradle(call));
                            continue;
                        }
                        Ok(host::Request::RunMaven(call)) => {
                            self.build(id, BuildCall::Maven(call));
                            continue;
                        }
                        Ok(request) => request.answer(&mut HostCalls { reader: &self }),
                        Err(error) => {
                            break format!("it asked for something Tarkka couldn't read: {error}");
                        }
                    };
                    let header = ToHost::HostReply { id };
                    if self.input.send((header, answer)).is_err() {
                        break "its process ended".to_owned();
                    }
                }
                Ok((FromHost::Failed(reason), _)) => break reason,
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                    break "its process ended".to_owned();
                }
                Err(error) => break format!("Tarkka couldn't read what it sent: {error}"),
            }
        };
        self.process.ended(reason);
        // Ends a call waiting on it.
        self.replies.send(None).ok();
    }

    /// Answers host call `id` once the build `call` asks for ends, on a thread of its own, giving
    /// up once the host stops or fails.
    fn build(&self, id: u64, call: BuildCall) {
        let (builds, input, process) = (
            self.builds.clone(),
            self.input.clone(),
            self.process.clone(),
        );
        let spawned = thread::Builder::new()
            .name(format!("{} plugin build", self.name))
            .spawn(move || {
                let built = builds.run(call, &|| process.is_over());
                input.send((ToHost::HostReply { id }, encode(&built))).ok();
            });
        if let Err(error) = spawned {
            let failed: Result<(), BuildError> = Err(BuildError::Failed(format!(
                "Tarkka couldn't start it: {error}"
            )));
            self.input
                .send((ToHost::HostReply { id }, encode(&failed)))
                .ok();
        }
    }

    /// Answers host call `id` with the bytes at `urls`, once they're downloaded, on a thread of
    /// its own, giving up once the host stops or fails.
    fn download(&self, id: u64, urls: Vec<String>) {
        let count = urls.len();
        let (downloads, input, process) = (
            self.downloads.clone(),
            self.input.clone(),
            self.process.clone(),
        );
        let spawned = thread::Builder::new()
            .name(format!("{} plugin downloads", self.name))
            .spawn(move || {
                let files = downloads.download(&urls, MAX_DOWNLOADED, &|| process.is_over());
                input.send((ToHost::HostReply { id }, encode(&files))).ok();
            });
        if let Err(error) = spawned {
            let failed =
                DownloadError::Failed(format!("Tarkka couldn't start downloading: {error}"));
            let files: Vec<Result<Vec<u8>, DownloadError>> = vec![Err(failed); count];
            self.input
                .send((ToHost::HostReply { id }, encode(&files)))
                .ok();
        }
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
                // Not a number would stay one however it's clamped.
                fraction: call.fraction.filter(|fraction| fraction.is_finite()),
            };
            language.progress(call.id, Some(progress));
        }
    }

    fn progress_end(&mut self, call: host::ProgressEnd) {
        if let Some(language) = &self.reader.language {
            language.progress(call.id, None);
        }
    }

    fn set_title_bar_item(&mut self, call: host::SetTitleBarItem) {
        if let Some(language) = &self.reader.language {
            language.set_item(call.id, Some(call.item));
        }
    }

    fn remove_title_bar_item(&mut self, call: host::RemoveTitleBarItem) {
        if let Some(language) = &self.reader.language {
            language.set_item(call.id, None);
        }
    }

    // The host answers these itself, where the plugin's folders are, so they never get here.

    fn list_files(&mut self, _: host::ListFiles) -> Result<Vec<String>, FileError> {
        Err(FileError::Refused)
    }

    fn read_files(&mut self, call: host::ReadFiles) -> Vec<Result<Vec<u8>, FileError>> {
        vec![Err(FileError::Refused); call.paths.len()]
    }

    // Answered on a thread of its own, by `Reader::download`.

    fn download(&mut self, call: host::Download) -> Vec<Result<Vec<u8>, DownloadError>> {
        vec![Err(DownloadError::Failed("it wasn't downloaded".into())); call.urls.len()]
    }

    // Nor by these, but by `Reader::build`.

    fn run_gradle(&mut self, _: host::RunGradle) -> Result<(), BuildError> {
        Err(BuildError::NotAllowed)
    }

    fn run_maven(&mut self, _: host::RunMaven) -> Result<(), BuildError> {
        Err(BuildError::NotAllowed)
    }
}

impl Instance {
    /// Makes `call`. An error means the plugin failed, or answered with something Tarkka can't
    /// read, after which it can't be used.
    pub fn call<C: Call + Into<calls::Request>>(&mut self, call: C) -> Result<C::Reply> {
        let request = encode(&call.into());
        if self.input.send((ToHost::Call, request)).is_err() {
            return Err(self.ended());
        }
        let Ok(Some(reply)) = self.replies.recv() else {
            return Err(self.ended());
        };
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
mod tests;
