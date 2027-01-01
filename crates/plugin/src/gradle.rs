//! Runs a worktree's own Gradle wrapper for a plugin, as only Gradle can say what a build
//! declares: its source folders, and the libraries each part compiles against.
//!
//! A build is a program, and a pull request under review can change it, so it runs in a sandbox
//! of its own, like rust-analyzer's build scripts do. It gets:
//!
//! - a copy of the worktree, so nothing it writes, such as a Git hook, lands in the worktree. The
//!   copy leaves out what Git ignores, which is where keys and tokens are kept, and the
//!   repository.
//! - a home for Gradle and a temporary folder for each repository, so what one pull request's
//!   build plants there can't reach another repository, and none of the user's own Gradle or
//!   Maven settings, which may hold credentials.
//! - the JDKs and the local Maven repository, to read.
//! - the internet, to download Gradle and libraries. So a pull request's build could send what's
//!   in the copy somewhere, but nothing else of the user's.
//!
//! Tarkka's own process writes nothing in folders a build may change, where a build could leave a
//! link that leads elsewhere. The copy is made by a plugin host, in a sandbox that may only read
//! the worktree and change the build's folder.

mod jdk;
mod mirror;

use std::{
    ffi::OsString,
    fmt::Debug,
    fs::{self, File, TryLockError},
    io::BufReader,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use plugin_protocol::{BuildError, build_folder, host};
use sandbox::{
    Policy, Stderr,
    folders::{prune, record, repository},
    path_key,
};

pub(crate) use mirror::Mirror;

use crate::{
    FolderKind,
    folders::Places,
    process::{self, HostCommand},
    wasm::Mount,
};

/// The Java agent that lets a JVM work in a Windows sandbox, whose source and reason are in
/// `java-agent`.
const AGENT: &[u8] = include_bytes!("../java-agent/sandbox-agent.jar");
/// The agent's name in the build's folder.
const AGENT_NAME: &str = "sandbox-agent.jar";
const WRAPPER: &str = "gradle/wrapper/gradle-wrapper";
/// The longest a build may take. The first of a large project downloads gigabytes.
const LONGEST: Duration = Duration::from_secs(45 * 60);
/// How often a build is checked for having ended, or its server having stopped.
const CHECK: Duration = Duration::from_millis(100);
/// How long its output has to end after it does, as it may have left a program holding it.
const OUTPUT_ENDS: Duration = Duration::from_secs(1);
/// How much of the end of its output is kept, to say what went wrong.
const KEPT_OUTPUT: usize = 256 << 10;
/// The most of it a plugin is told.
const TOLD_OUTPUT: usize = 4 << 10;

/// Lists a worktree's files, relative to it, those Git ignores left out.
pub type ListFiles = Arc<dyn Fn(&Path) -> Result<Vec<PathBuf>> + Send + Sync>;

/// Runs a build, for [`Builds`].
pub(crate) trait Build: Debug + Send + Sync {
    /// Runs what `call` says, giving up once `cancelled` says to.
    fn run(
        &self,
        call: host::RunGradle,
        cancelled: &dyn Fn() -> bool,
    ) -> std::result::Result<(), BuildError>;
}

/// What a plugin's host may build, and how: nothing without the `build-tools` permission.
#[derive(Clone, Debug, Default)]
pub(crate) struct Builds(pub Option<Arc<dyn Build>>);

impl Builds {
    pub fn run(
        &self,
        call: host::RunGradle,
        cancelled: &dyn Fn() -> bool,
    ) -> std::result::Result<(), BuildError> {
        match &self.0 {
            Some(build) => build.run(call, cancelled),
            None => Err(BuildError::NotAllowed),
        }
    }
}

/// The folders a worktree's builds have.
#[derive(Clone, Debug)]
struct Folders {
    /// Holds a folder for each worktree, with its lock and record beside it.
    worktrees: PathBuf,
    /// The worktree's name there.
    key: String,
    /// The worktree's, with the copy of it in `project`.
    build: PathBuf,
    /// The repository's, with Gradle's home in `home`.
    shared: PathBuf,
}

/// Runs a worktree's Gradle wrapper.
pub(crate) struct Gradle {
    worktree: PathBuf,
    folders: Folders,
    /// The plugin's key, which names the sandboxes.
    plugin: String,
    host: HostCommand,
    places: Places,
    sandbox_state: PathBuf,
    files: ListFiles,
}

impl Debug for Gradle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gradle")
            .field("worktree", &self.worktree)
            .finish_non_exhaustive()
    }
}

impl Gradle {
    /// Makes the folders for `worktree` in `builds`, and removes those of worktrees and
    /// repositories that are gone.
    pub fn new(
        worktree: &Path,
        builds: &Path,
        plugin: String,
        host: HostCommand,
        places: Places,
        sandbox_state: PathBuf,
        files: ListFiles,
    ) -> Result<Self> {
        let (worktrees, repositories) = (builds.join("worktrees"), builds.join("repositories"));
        let folders = Folders {
            build: record(&worktrees, worktree)?,
            shared: record(&repositories, &repository(worktree))?,
            key: path_key(worktree),
            worktrees: worktrees.clone(),
        };
        // A Gradle home takes a while to remove, which the server needn't wait for.
        thread::Builder::new()
            .name("build folders cleanup".into())
            .spawn(move || {
                prune(&worktrees);
                prune(&repositories);
            })
            .ok();
        Ok(Self {
            worktree: worktree.to_path_buf(),
            folders,
            plugin,
            host,
            places,
            sandbox_state,
            files,
        })
    }

    /// Where the plugin sees what builds make.
    pub fn mounts(&self) -> [Mount; 2] {
        let mount = |host: &Path, guest: &str| Mount {
            host: host.to_path_buf(),
            guest: guest.into(),
            writable: false,
        };
        [
            mount(&self.folders.build, build_folder::WORKTREE),
            mount(&self.folders.shared, build_folder::GRADLE),
        ]
    }

    /// Waits for any other build of the worktree to end, in this Tarkka or another, and keeps
    /// others from starting until the file is dropped. `None` once `cancelled` says to give up.
    fn lock(&self, cancelled: &dyn Fn() -> bool) -> Result<Option<File>> {
        let Folders { worktrees, key, .. } = &self.folders;
        let lock = File::create(worktrees.join(format!("{key}.lock")))?;
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(Some(lock)),
                Err(TryLockError::WouldBlock) if cancelled() => return Ok(None),
                Err(TryLockError::WouldBlock) => thread::sleep(CHECK),
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
    }

    /// Copies the worktree, `files` and the agent into the build's folder, in a sandbox.
    fn copy(&self, files: Vec<plugin_protocol::BuildFile>) -> Result<()> {
        let mut inputs = vec![(AGENT_NAME.to_owned(), AGENT.to_vec())];
        for file in files {
            let mut parts = Path::new(&file.name).components();
            let plain = matches!(
                (parts.next(), parts.next()),
                (Some(std::path::Component::Normal(_)), None)
            );
            if !plain || file.name.contains(['/', '\\', ':']) {
                bail!("{:?} isn't a plain file name", file.name);
            }
            inputs.push((format!("{}/{}", mirror::FILES, file.name), file.contents));
        }
        let policy = Policy {
            name: format!("build.{}", self.plugin),
            read: vec![self.worktree.clone()],
            write: vec![self.folders.build.clone()],
            state: Some(self.sandbox_state.clone()),
            network: false,
            listen: false,
        };
        process::mirror(
            &self.host,
            policy,
            Mirror {
                worktree: self.worktree.clone(),
                files: (self.files)(&self.worktree).context("Couldn't list the project's files")?,
                build: self.folders.build.clone(),
                inputs,
            },
        )
        .context("Couldn't copy the project to build it")
    }

    fn command(&self, jdk: &Path, jdks: &[PathBuf], args: &[String]) -> sandbox::Command {
        let Folders { build, shared, .. } = &self.folders;
        let project = build.join(mirror::PROJECT);
        let (temp, user) = (shared.join("temp"), shared.join("user"));
        let maven = self.places.find(FolderKind::MavenRepository).pop();
        let mut read = jdks.to_vec();
        read.extend(maven.iter().map(|maven| maven.path.clone()));
        let policy = Policy {
            name: format!("build.{}", self.plugin),
            read,
            write: vec![
                build.clone(),
                shared.clone(),
                shared.join("home"),
                user.clone(),
            ],
            state: Some(self.sandbox_state.clone()),
            network: true,
            listen: true,
        };
        // For the wrapper, the process it starts Gradle in, and any it runs a compiler in.
        let mut options = format!(
            "-Djava.io.tmpdir={} -Duser.home={}",
            quoted(&temp),
            quoted(&user)
        );
        if let Some(maven) = &maven {
            options += &format!(" -Dmaven.repo.local={}", quoted(&maven.path));
        }
        if cfg!(windows) {
            options += &format!(" -javaagent:{}", quoted(&build.join(AGENT_NAME)));
        }
        let mut command = sandbox::Command::new(java(jdk), policy);
        command
            .current_dir(&project)
            .temp(&temp)
            .stderr(Stderr::Output)
            .env("JAVA_HOME", jdk)
            .env("GRADLE_USER_HOME", shared.join("home"))
            .env("JAVA_TOOL_OPTIONS", options)
            .env("HOME", &user);
        if cfg!(windows) {
            command.env("USERPROFILE", &user);
        }
        let listed: Vec<_> = (jdks.iter())
            .map(|jdk| jdk.display().to_string())
            .filter(|jdk| !jdk.contains(','))
            .collect();
        let mut home = OsString::from("-Dorg.gradle.java.home=");
        home.push(jdk);
        command
            // The wrapper itself needs little.
            .args(["-Xmx64m", "-Dorg.gradle.appname=gradlew", "-cp"])
            .arg(project.join(format!("{WRAPPER}.jar")))
            .arg("org.gradle.wrapper.GradleWrapperMain")
            // A daemon would outlive the build, and end with the sandbox anyway.
            .args(["--no-daemon", "--console=plain"])
            .arg(home)
            .arg(format!(
                "-Porg.gradle.java.installations.paths={}",
                listed.join(",")
            ));
        let build = build.display().to_string();
        command.args(args.iter().map(|arg| arg.replace("{build}", &build)));
        command
    }

    /// Runs the build, or gives why not.
    fn build(
        &self,
        call: host::RunGradle,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<std::result::Result<(), BuildError>> {
        let properties = self.worktree.join(format!("{WRAPPER}.properties"));
        if !self.worktree.join(format!("{WRAPPER}.jar")).is_file() || !properties.is_file() {
            return Ok(Err(BuildError::NoWrapper));
        }
        let jdks: Vec<PathBuf> = (self.places.find(FolderKind::Jdks).into_iter())
            .map(|jdk| jdk.path)
            .collect();
        let jdk = match jdk::choose(&fs::read_to_string(&properties)?, &jdks) {
            Ok(jdk) => jdk,
            Err(needed) => return Ok(Err(BuildError::NoJdk(needed))),
        };
        let Some(_lock) = self.lock(cancelled)? else {
            bail!("its server stopped");
        };
        self.copy(call.files)?;
        let mut child = self.command(&jdk, &jdks, &call.args).spawn()?;
        drop(child.stdin.take());
        let output = child.stdout.take().context("it has no output")?;
        let kept = Arc::new(Mutex::new(Vec::new()));
        let (reading, read) = mpsc::channel::<()>();
        thread::Builder::new().name("build output".into()).spawn({
            let kept = kept.clone();
            move || {
                let _reading = reading;
                keep_end(BufReader::new(output), &kept);
            }
        })?;
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if cancelled() {
                child.kill().ok();
                bail!("its server stopped");
            }
            if started.elapsed() > LONGEST {
                child.kill().ok();
                bail!("it took more than {} minutes", LONGEST.as_secs() / 60);
            }
            thread::sleep(CHECK);
        };
        // Whatever it left running, which may hold its output open.
        child.kill().ok();
        read.recv_timeout(OUTPUT_ENDS).ok();
        if status.success() {
            return Ok(Ok(()));
        }
        let kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        let reason = what_went_wrong(&String::from_utf8_lossy(&kept));
        Ok(Err(BuildError::Failed(reason)))
    }
}

impl Build for Gradle {
    fn run(
        &self,
        call: host::RunGradle,
        cancelled: &dyn Fn() -> bool,
    ) -> std::result::Result<(), BuildError> {
        (self.build(call, cancelled))
            .unwrap_or_else(|error| Err(BuildError::Failed(format!("{error:#}"))))
    }
}

fn java(jdk: &Path) -> PathBuf {
    let name = if cfg!(windows) { "java.exe" } else { "java" };
    jdk.join("bin").join(name)
}

/// `path` as one word of `JAVA_TOOL_OPTIONS`, which are split at spaces outside quotes.
fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

/// Reads `output` to its end, keeping the last [`KEPT_OUTPUT`] of it in `kept`.
fn keep_end(mut output: impl std::io::Read, kept: &Mutex<Vec<u8>>) {
    let mut buffer = vec![0; 16 << 10];
    while let Ok(read @ 1..) = output.read(&mut buffer) {
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.extend_from_slice(&buffer[..read]);
        let extra = kept.len().saturating_sub(KEPT_OUTPUT);
        kept.drain(..extra);
    }
}

/// What a failed build's `output` says went wrong: Gradle's own words for it, or else the last
/// lines, as when Gradle couldn't be downloaded.
fn what_went_wrong(output: &str) -> String {
    const WRONG: &str = "* What went wrong:";
    let said = match output.rfind(WRONG) {
        Some(at) => {
            let said = &output[at + WRONG.len()..];
            said.split("\n* ").next().unwrap_or(said).trim().to_owned()
        }
        None => {
            let lines: Vec<_> = (output.lines())
                .filter(|line| !line.trim().is_empty())
                // Java says so for each JVM started.
                .filter(|line| !line.starts_with("Picked up JAVA_TOOL_OPTIONS"))
                .collect();
            lines[lines.len().saturating_sub(12)..].join("\n")
        }
    };
    if said.is_empty() {
        return "it failed without saying why".into();
    }
    let end = (0..=TOLD_OUTPUT.min(said.len()))
        .rev()
        .find(|&end| said.is_char_boundary(end));
    said[..end.unwrap_or(0)].to_owned()
}

#[cfg(test)]
mod tests;
