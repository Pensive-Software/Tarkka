//! Runs a worktree's own build tool for a plugin, as only that can say what a build declares: its
//! source folders, and the libraries each part compiles against. [`gradle`] runs its Gradle
//! wrapper, and [`maven`] its Maven.
//!
//! In the user's own worktrees a build runs as they'd run it themselves, with their environment and
//! home folder, but for the copy and the tool's own folders below.
//!
//! A build is a program, and a pull request under review can change it, so for one it runs in a
//! sandbox of its own, like rust-analyzer's build scripts do. It gets:
//!
//! - a copy of the worktree, so nothing it writes, such as a Git hook, lands in the worktree. The
//!   copy leaves out what Git ignores, which is where keys and tokens are kept, and the
//!   repository.
//! - for each repository, a folder for each build tool, with the tool's own home or repository and
//!   a temporary folder, so what one pull request's build plants there can't reach another
//!   repository, and none of the user's own Gradle or Maven settings, which may hold credentials.
//! - the JDKs and, unless the user turned that off, the local Maven repository, to read.
//! - the internet, to download the tool and libraries. So a pull request's build could send what's
//!   in the copy or that repository somewhere, but nothing else of the user's.
//!
//! Tarkka's own process writes nothing in folders a build may change, where a build could leave a
//! link that leads elsewhere. The copy is made by a plugin host, for a pull request in a sandbox
//! that may only read its files and change the build's folder.

mod gradle;
mod jdk;
mod maven;
mod mirror;

use std::{
    fmt::Debug,
    fs::{File, TryLockError},
    io::BufReader,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use plugin_protocol::{BuildError, BuildFile, build_folder, host};
use sandbox::{
    Policy, Stderr,
    folders::{record, repository},
    path_key,
};

pub(crate) use maven::version as maven_version;
pub(crate) use mirror::Mirror;

use crate::{
    FolderKind, archive,
    download::{Downloads, Fetch},
    folders::{Found, Places},
    language::prune_later,
    process::{self, HostCommand},
    wasm::Mount,
};

/// The Java agent that lets a JVM work in a Windows sandbox, whose source and reason are in
/// `java-agent`.
const AGENT: &[u8] = include_bytes!("../java-agent/sandbox-agent.jar");
/// The agent's name in the build's folder.
const AGENT_NAME: &str = "sandbox-agent.jar";
/// Names the options every JVM takes from its environment.
const JAVA_OPTIONS: &str = "JAVA_TOOL_OPTIONS";
/// The longest a build may take. The first of a large project downloads gigabytes.
const LONGEST: Duration = Duration::from_secs(45 * 60);
/// How often a build is checked for having ended, or its server having stopped.
const CHECK: Duration = Duration::from_millis(100);
/// How long its output has to end after it does, as it may have left a program holding it.
const OUTPUT_ENDS: Duration = Duration::from_secs(1);
/// How much of the end of its output is kept, to say what went wrong.
const KEPT_OUTPUT: usize = 256 << 10;
/// Why a build ends that's no longer wanted.
pub(crate) const STOPPED: &str = "its server stopped";
/// The most of it a plugin is told.
const TOLD_OUTPUT: usize = 4 << 10;

/// Lists a worktree's files, relative to it, those Git ignores left out.
pub type ListFiles = Arc<dyn Fn(&Path) -> Result<Vec<PathBuf>> + Send + Sync>;

/// How a build went, for the plugin that asked for it.
type Built = std::result::Result<(), BuildError>;

/// Says when a build isn't wanted any more.
pub(crate) type Cancelled<'a> = &'a (dyn Fn() -> bool + Sync);

/// A build a plugin asks for.
#[derive(Debug)]
pub(crate) enum BuildCall {
    Gradle(host::RunGradle),
    Maven(host::RunMaven),
}

/// Runs a build, for [`Builds`].
pub(crate) trait Build: Debug + Send + Sync {
    /// Runs what `call` says, giving up once `cancelled` says to.
    fn run(&self, call: BuildCall, cancelled: Cancelled<'_>) -> Built;
}

/// What a plugin's host may build, and how: nothing without the `build-tools` permission.
#[derive(Clone, Debug, Default)]
pub(crate) struct Builds(pub Option<Arc<dyn Build>>);

impl Builds {
    pub fn run(&self, call: BuildCall, cancelled: Cancelled<'_>) -> Built {
        match &self.0 {
            Some(build) => build.run(call, cancelled),
            None => Err(BuildError::NotAllowed),
        }
    }
}

/// The folders a worktree's builds have.
#[derive(Clone, Debug)]
struct Folders {
    /// The worktree's, with the copy of it in `project`.
    build: PathBuf,
    /// The repository's for Gradle, with Gradle's home in `home`.
    gradle: PathBuf,
    /// The repository's for Maven, with Maven's local repository in `repository`.
    maven: PathBuf,
    /// The repository's copies of Maven, which no build may change.
    mavens: PathBuf,
}

/// Runs a worktree's builds.
pub(crate) struct WorktreeBuilds {
    worktree: PathBuf,
    folders: Folders,
    /// What the sandbox the copy is made in is called. It may read what Git ignores, so it's never
    /// a build's: on Windows, programs in sandboxes of one name can take each other over.
    copy_sandbox: String,
    /// What the builds' sandbox is called, for the repository, so another's builds can't be
    /// reached. Builds of one repository's worktrees share its folders anyway.
    build_sandbox: String,
    host: HostCommand,
    places: Places,
    /// Whether builds, and the copy they run in, have sandboxes.
    sandboxed: bool,
    sandbox_state: PathBuf,
    files: ListFiles,
    reads_repository: bool,
    /// Downloads Maven, which the build has the internet to do itself.
    downloads: Downloads,
}

impl Debug for WorktreeBuilds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorktreeBuilds")
            .field("worktree", &self.worktree)
            .finish_non_exhaustive()
    }
}

/// What [`WorktreeBuilds::new`] runs builds with.
pub(crate) struct Tools {
    /// The plugin's key, which names the sandboxes.
    pub plugin: String,
    pub host: HostCommand,
    pub places: Places,
    /// Whether builds run in a sandbox.
    pub sandboxed: bool,
    pub sandbox_state: PathBuf,
    pub files: ListFiles,
    /// Whether builds may read the user's own local Maven repository.
    pub reads_repository: bool,
    pub fetch: Arc<dyn Fetch>,
}

impl WorktreeBuilds {
    /// Makes the folders for `worktree` in `builds`, and removes those of worktrees and
    /// repositories that are gone.
    pub fn new(worktree: &Path, builds: &Path, tools: Tools) -> Result<Self> {
        let [worktrees, gradle, maven, mavens] =
            ["worktrees", "repositories", "maven", "mavens"].map(|name| builds.join(name));
        let repository = repository(worktree);
        let folders = Folders {
            build: record(&worktrees, worktree)?,
            gradle: record(&gradle, &repository)?,
            maven: record(&maven, &repository)?,
            mavens: record(&mavens, &repository)?,
        };
        prune_later(vec![worktrees, gradle, maven, mavens]);
        let Tools {
            plugin,
            host,
            places,
            sandboxed,
            sandbox_state,
            files,
            reads_repository,
            fetch,
        } = tools;
        Ok(Self {
            worktree: worktree.to_path_buf(),
            folders,
            copy_sandbox: format!("copy.{plugin}"),
            build_sandbox: format!("build.{plugin}.{}", path_key(&repository)),
            host,
            places,
            sandboxed,
            sandbox_state,
            files,
            reads_repository,
            downloads: Downloads::new(true, fetch),
        })
    }

    /// Where the plugin sees what builds make.
    pub fn mounts(&self) -> [Mount; 3] {
        let mount = |host: &Path, guest: &str| Mount {
            host: host.to_path_buf(),
            guest: guest.into(),
            writable: false,
        };
        [
            mount(&self.folders.build, build_folder::WORKTREE),
            mount(&self.folders.gradle, build_folder::GRADLE),
            mount(&self.folders.maven, build_folder::MAVEN),
        ]
    }

    /// Waits for any other build that uses `folder`, one of [`Folders`], to end, in this Tarkka or
    /// another, and keeps others from starting until the file is dropped. Fails once `cancelled`
    /// says to give up.
    fn lock(&self, folder: &Path, cancelled: Cancelled<'_>) -> Result<File> {
        // Beside it, where no build can change it.
        let mut name = folder.file_name().unwrap_or_default().to_owned();
        name.push(".lock");
        let lock = File::create(folder.with_file_name(name))?;
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(lock),
                Err(TryLockError::WouldBlock) if cancelled() => bail!(STOPPED),
                Err(TryLockError::WouldBlock) => thread::sleep(CHECK),
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
    }

    /// Copies the worktree, `files` and the agent into the build's folder, with `more` files beside
    /// the agent.
    fn copy(
        &self,
        files: Vec<BuildFile>,
        more: Vec<(String, Vec<u8>)>,
        cancelled: Cancelled<'_>,
    ) -> Result<()> {
        let mut inputs = vec![(AGENT_NAME.to_owned(), AGENT.to_vec())];
        inputs.extend(more);
        for file in files {
            if let Some(problem) = file.name.split('/').find_map(archive::problem_with) {
                bail!(
                    "{:?} can't be the name of a file for a build, as {problem}",
                    file.name
                );
            }
            inputs.push((format!("{}/{}", mirror::FILES, file.name), file.contents));
        }
        let policy = self.sandboxed.then(|| Policy {
            name: self.copy_sandbox.clone(),
            read: vec![self.worktree.clone()],
            write: vec![self.folders.build.clone()],
            state: Some(self.sandbox_state.clone()),
            network: false,
            listen: false,
        });
        process::mirror(
            &self.host,
            policy,
            Mirror {
                worktree: self.worktree.clone(),
                files: (self.files)(&self.worktree).context("Couldn't list the project's files")?,
                build: self.folders.build.clone(),
                inputs,
            },
            cancelled,
        )
        .context("Couldn't copy the project to build it")
    }

    /// The copy of the worktree builds run in.
    fn project(&self) -> PathBuf {
        self.folders.build.join(mirror::PROJECT)
    }

    /// The JDKs on this machine, with the names plugins know them by.
    fn jdks(&self) -> Vec<Found> {
        self.places.find(FolderKind::Jdks)
    }

    /// The user's own local Maven repository, if they have one that builds may read.
    fn user_repository(&self) -> Option<PathBuf> {
        if !self.reads_repository {
            return None;
        }
        let found = self.places.find(FolderKind::MavenRepository).pop();
        found.map(|found| found.path)
    }

    /// Runs `jdk`'s Java in the copy of the worktree. Every JVM the build starts gets `options`.
    ///
    /// The build's sandbox, if it has one, may change the worktree's build folder and `shared`, the
    /// repository's folder for the build tool, and read `jdks` and `read`, and more options give it
    /// folders of its own there.
    fn java(
        &self,
        jdk: &Path,
        jdks: &[PathBuf],
        shared: &Path,
        read: &[PathBuf],
        options: &str,
    ) -> sandbox::Command {
        if !self.sandboxed {
            let mut command = sandbox::Command::unconfined(java(jdk));
            command
                .current_dir(self.project())
                .stderr(Stderr::Output)
                .env("JAVA_HOME", jdk);
            if !options.is_empty() {
                // After the user's own, as the last of two alike is used.
                let mut all = std::env::var_os(JAVA_OPTIONS).unwrap_or_default();
                all.push(options);
                command.env(JAVA_OPTIONS, all);
            }
            return command;
        }
        let build = &self.folders.build;
        let (temp, user) = (shared.join("temp"), shared.join("user"));
        let policy = Policy {
            name: self.build_sandbox.clone(),
            read: [jdks, read].concat(),
            write: vec![build.clone(), shared.to_path_buf(), user.clone()],
            state: Some(self.sandbox_state.clone()),
            network: true,
            listen: true,
        };
        // For the build tool, and the processes it runs builds and compilers in.
        let mut options = format!(
            "-Djava.io.tmpdir={} -Duser.home={}{options}",
            quoted(&temp),
            quoted(&user)
        );
        if cfg!(windows) {
            options += &format!(" -javaagent:{}", quoted(&build.join(AGENT_NAME)));
        }
        let mut command = sandbox::Command::new(java(jdk), policy);
        for settings in maven::installed_settings(&self.places) {
            command.hide(settings);
        }
        command
            // Java uses no proxy that Tarkka's environment names.
            .without_network_settings()
            .stay_in_group()
            .current_dir(self.project())
            .temp(&temp)
            .stderr(Stderr::Output)
            .env("JAVA_HOME", jdk)
            .env(JAVA_OPTIONS, options)
            .env("HOME", &user);
        if cfg!(windows) {
            command.env("USERPROFILE", &user);
        }
        command
    }

    /// The plugin's `args`, with the paths the build knows its folders by in place of their
    /// names.
    fn args(&self, args: &[String]) -> Vec<String> {
        let build = self.folders.build.display().to_string();
        (args.iter())
            .map(|arg| arg.replace("{build}", &build))
            .collect()
    }

    /// Runs what `command` makes for the JDK `choose` picks of `jdks`, or for another when a
    /// sandbox can't read that one, and gives what `what_went_wrong` finds in a failed one's output.
    fn run_on(
        &self,
        mut jdks: Vec<Found>,
        choose: impl Fn(&[Found]) -> std::result::Result<PathBuf, String>,
        command: impl Fn(&Path, &[PathBuf]) -> Result<sandbox::Command>,
        what_went_wrong: fn(&str) -> String,
        cancelled: Cancelled<'_>,
    ) -> Result<Built> {
        let mut unreadable: Option<PathBuf> = None;
        loop {
            let jdk = match (choose(&jdks), unreadable) {
                (Ok(jdk), _) => jdk,
                (Err(needed), None) => return Ok(Err(BuildError::NoJdk(needed))),
                (Err(needed), Some(jdk)) => {
                    return Ok(Err(BuildError::NoJdk(format!(
                        "{needed} There's one at {}, but only an administrator can let a sandbox \
                         read it.",
                        jdk.display()
                    ))));
                }
            };
            let paths: Vec<_> = jdks.iter().map(|jdk| jdk.path.clone()).collect();
            let child = command(&jdk, &paths)?.spawn()?;
            if child.unreadable().contains(&jdk) {
                jdks.retain(|found| found.path != jdk);
                unreadable = Some(jdk);
                continue;
            }
            return Ok(match self.finish(child, cancelled)? {
                Some(output) => Err(failed(&what_went_wrong(&output))),
                None => Ok(()),
            });
        }
    }

    /// Waits for `child` to end, giving the end of its output if it failed.
    fn finish(
        &self,
        mut child: sandbox::Child,
        cancelled: Cancelled<'_>,
    ) -> Result<Option<String>> {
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
                bail!(STOPPED);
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
            return Ok(None);
        }
        let kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(Some(String::from_utf8_lossy(&kept).into_owned()))
    }
}

impl Build for WorktreeBuilds {
    fn run(&self, call: BuildCall, cancelled: Cancelled<'_>) -> Built {
        let settings = maven::installed_settings(&self.places);
        // Without a sandbox, it reads what the user's own builds do.
        if self.sandboxed
            && let Some(why) = maven::exposed(&settings, sandbox::reads_anyway)
        {
            return Err(BuildError::Failed(why));
        }
        match call {
            BuildCall::Gradle(call) => self.gradle(call, cancelled),
            BuildCall::Maven(call) => self.maven(call, cancelled),
        }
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

/// The last lines of a failed build's `output`, for one that didn't say what went wrong.
fn last_lines(output: &str) -> String {
    let lines: Vec<_> = (output.lines())
        .filter(|line| !line.trim().is_empty())
        // Java says so for each JVM started.
        .filter(|line| !line.starts_with("Picked up JAVA_TOOL_OPTIONS"))
        .collect();
    lines[lines.len().saturating_sub(12)..].join("\n")
}

/// A build that failed because of `said`, as much of it as a plugin is told.
fn failed(said: &str) -> BuildError {
    if said.is_empty() {
        return BuildError::Failed("it failed without saying why".into());
    }
    let end = (0..=TOLD_OUTPUT.min(said.len()))
        .rev()
        .find(|&end| said.is_char_boundary(end));
    BuildError::Failed(said[..end.unwrap_or(0)].to_owned())
}

#[cfg(test)]
mod tests;
