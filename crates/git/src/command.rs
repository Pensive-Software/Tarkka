//! How Tarkka starts `git`: the one it found, in a clean environment, with no terminal prompts
//! and no console window. In a repository that isn't trusted, it runs nothing the repository's config
//! names.

use std::{
    env,
    error::Error,
    ffi::{OsStr, OsString},
    fmt,
    io::{self, Read, Write as _},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::LazyLock,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use model::{GitBackend as _, Prompts, Trust};

use crate::{GitCli, find, parse, repo_config};

/// The variables that point Git at one repository, as `git rev-parse --local-env-vars` lists
/// them. Inherited from a Git hook or a shell, they would override `-C`.
const LOCAL_ENV_VARS: &[&str] = &[
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

pub(crate) fn clean(git: &Path) -> Command {
    let mut command = Command::new(git);
    command
        // Git must never wait for a password on a terminal nobody can see.
        .env("GIT_TERMINAL_PROMPT", "0")
        // Nor for an editor, which outranks `core.editor` when the user's shell sets one. Git
        // keeps the message it would have opened as it is.
        .env("GIT_EDITOR", "true")
        // Skipping optional locks keeps reads from failing the user's own Git commands.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null());
    for var in LOCAL_ENV_VARS {
        command.env_remove(var);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Without it, every call flashes a console window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

impl GitCli {
    /// Runs Git in `dir`, as far as its repository is trusted. A restricted repository's config is
    /// listed here, once, for each command after to switch off what it names.
    pub(crate) fn at<'a>(&'a self, dir: &'a Path, trust: Trust) -> Result<Runner<'a>> {
        let mut runner = Runner {
            cli: self,
            dir,
            trust,
            prompts: Prompts::Allowed,
            limit: None,
            shell_path: match trust {
                Trust::Trusted => LazyLock::get(&self.shell_path).and_then(Option::as_deref),
                Trust::Restricted => None,
            },
            overrides: Vec::new(),
            apart: None,
        };
        if trust == Trust::Restricted {
            // Listing the config runs nothing it names, so it needs no overrides itself.
            runner.overrides = repo_config::overrides(&runner.git(repo_config::LIST)?);
        }
        Ok(runner)
    }

    /// Fails in a restricted repository. Only commands that change a repository run its hooks, and
    /// nothing in the overrides switches those off. The first call waits for the `PATH` of the
    /// user's shell, where hooks expect to find programs.
    pub(crate) fn writing<'a>(&'a self, dir: &'a Path, trust: Trust) -> Result<Runner<'a>> {
        trust.allow_write()?;
        LazyLock::force(&self.shell_path);
        self.at(dir, trust)
    }
}

pub(crate) struct Runner<'a> {
    cli: &'a GitCli,
    dir: &'a Path,
    trust: Trust,
    prompts: Prompts,
    limit: Option<Duration>,
    /// Missing until a first write has waited for it, which a read never does.
    shell_path: Option<&'a OsStr>,
    /// Settings that win over every config file.
    overrides: Vec<(OsString, &'static str)>,
    apart: Option<Apart<'a>>,
}

/// The files and index Git uses in place of the worktree's.
struct Apart<'a> {
    files: &'a Path,
    index: &'a Path,
}

/// How long Git that may not ask for a password runs. Nobody can answer it, so a remote that
/// doesn't respond, or SSH waiting on a terminal, would otherwise keep it running forever. A
/// pull the user clicks meanwhile waits for it, so it's kept short.
const UNATTENDED_LIMIT: Duration = Duration::from_secs(60);

impl<'a> Runner<'a> {
    /// Runs Git in the worktree Git lists at `dir`, for a repository that keeps `trust_key`. Git
    /// goes on listing one after another repository takes its place, which keeps another key or
    /// none, and is restricted.
    pub(crate) fn at_worktree<'b>(
        &self,
        dir: &'b Path,
        trust_key: Option<&str>,
    ) -> Result<Runner<'b>>
    where
        'a: 'b,
    {
        let replaced = self.trust == Trust::Trusted
            && dir != self.dir
            && self.cli.trust_key(dir).as_deref() != trust_key;
        let trust = match replaced {
            true => Trust::Restricted,
            false => self.trust,
        };
        self.cli.at(dir, trust)
    }

    /// Lets Git open a window to ask for a password, or stops it, with a time limit then.
    pub(crate) fn prompting(self, prompts: Prompts) -> Self {
        let limit = (prompts == Prompts::Never).then_some(UNATTENDED_LIMIT);
        Self {
            prompts,
            limit,
            ..self
        }
    }

    /// Has Git write the worktree's files in `files`, and its index at `index`, with `settings`
    /// over those of every config file.
    pub(crate) fn apart(
        self,
        files: &'a Path,
        index: &'a Path,
        settings: Vec<(OsString, &'static str)>,
    ) -> Self {
        Self {
            overrides: settings,
            apart: Some(Apart { files, index }),
            ..self
        }
    }

    #[cfg(all(test, unix))]
    pub(crate) fn limited(self, limit: Duration) -> Self {
        Self {
            limit: Some(limit),
            ..self
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        self.dir
    }

    /// What a status or diff adds, so a restricted repository's submodules are compared only by
    /// their commits.
    pub(crate) fn submodule_args(&self) -> &'static [&'static str] {
        match self.trust {
            Trust::Trusted => &[],
            Trust::Restricted => &[parse::NO_SUBMODULE_FILES],
        }
    }

    pub(crate) fn command(&self) -> Result<Command> {
        let mut command = clean(&self.cli.finder.git()?.path);
        command.arg("-C").arg(self.dir);
        if !cfg!(windows)
            && let Some(ours) = env::var_os("PATH")
        {
            command.env("PATH", find::search_path(self.shell_path, &ours));
        }
        if self.prompts == Prompts::Never {
            // An empty askpass makes Git skip `core.askPass` and `SSH_ASKPASS` both.
            command
                .env("GIT_ASKPASS", "")
                .env("SSH_ASKPASS_REQUIRE", "never");
            // Newer Git asks nothing with it, and neither does Git Credential Manager's window.
            command.args(["-c", "credential.interactive=never"]);
            // Out of the terminal's foreground group, SSH stops if it tries to read the terminal
            // it was started from, instead of waiting there for an answer.
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
        }
        if self.trust == Trust::Restricted {
            // A partial clone fetches an object it's missing, running the transport its config
            // names. This allows no transport, whatever the config says, so the fetch fails first.
            command.env("GIT_ALLOW_PROTOCOL", "none");
        }
        if let Some(Apart { files, index }) = self.apart {
            command
                .env("GIT_WORK_TREE", files)
                .env("GIT_INDEX_FILE", index);
        }
        if !self.overrides.is_empty() {
            // These win over every config file and, unlike `-c`, keep a key with `=` in it whole.
            command.env("GIT_CONFIG_COUNT", self.overrides.len().to_string());
            for (index, (key, value)) in self.overrides.iter().enumerate() {
                command
                    .env(format!("GIT_CONFIG_KEY_{index}"), key)
                    .env(format!("GIT_CONFIG_VALUE_{index}"), value);
            }
        }
        Ok(command)
    }

    pub(crate) fn git(&self, args: &[impl AsRef<OsStr>]) -> Result<Vec<u8>> {
        self.git_with_input(args, None)
    }

    pub(crate) fn git_with_input(
        &self,
        args: &[impl AsRef<OsStr>],
        input: Option<&[u8]>,
    ) -> Result<Vec<u8>> {
        let mut command = self.command()?;
        command
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if input.is_some() {
            command.stdin(Stdio::piped());
        }
        let child = match command.spawn() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // Git was uninstalled since it was found. This call says why, unless another Git
                // turned up, which the next call runs.
                self.cli.finder.forget();
                self.cli.finder.git()?;
                return Err(error).context("couldn't start Git");
            }
            started => started.context("couldn't start Git")?,
        };
        finish(child, self.dir, args, input, self.limit)
    }
}

/// A command Git ran and gave up on.
#[derive(Debug)]
pub(crate) struct GitFailed {
    args: String,
    dir: PathBuf,
    /// What Git printed about it, which is nothing when it was killed.
    pub(crate) reason: String,
    pub(crate) stdout: String,
}

impl fmt::Display for GitFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            args, dir, reason, ..
        } = self;
        write!(f, "`git {args}` failed in {}: {reason}", dir.display())
    }
}

impl Error for GitFailed {}

fn finish(
    mut child: Child,
    dir: &Path,
    args: &[impl AsRef<OsStr>],
    input: Option<&[u8]>,
    limit: Option<Duration>,
) -> Result<Vec<u8>> {
    let stdin = child.stdin.take();
    let (written, output) = thread::scope(|scope| {
        // Written while the output is read, since Git stops reading once what it prints fills the
        // pipe. Dropping stdin closes it, which ends the input.
        let writing = input.zip(stdin);
        let writing = writing.map(|(input, mut stdin)| scope.spawn(move || stdin.write_all(input)));
        let output = match limit {
            None => child.wait_with_output().map(Some),
            Some(limit) => wait_at_most(child, limit),
        };
        let written = writing.map_or(Ok(()), |writing| writing.join().expect("it doesn't panic"));
        (written, output)
    });
    let args: Vec<_> = args
        .iter()
        .map(|arg| arg.as_ref().to_string_lossy())
        .collect();
    let Some(output) = output.context("couldn't read what Git printed")? else {
        bail!(
            "`git {}` was stopped in {} after {} seconds",
            args.join(" "),
            dir.display(),
            limit.unwrap_or_default().as_secs()
        );
    };
    if !output.status.success() {
        bail!(GitFailed {
            args: args.join(" "),
            dir: dir.to_path_buf(),
            reason: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        });
    }
    // Checked after Git's own error, which says more when Git stopped reading early.
    written.context("couldn't write to `git`")?;
    Ok(output.stdout)
}

/// What `child` printed once it ends, or `None` when it's killed for running past `limit`. What
/// it prints is read on threads of its own, so a full pipe never stops it.
fn wait_at_most(mut child: Child, limit: Duration) -> io::Result<Option<Output>> {
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut printed = Vec::new();
            if let Some(mut pipe) = pipe {
                pipe.read_to_end(&mut printed).ok();
            }
            printed
        })
    };
    let stdout = read(child.stdout.take().map(|it| Box::new(it) as _));
    let stderr = read(child.stderr.take().map(|it| Box::new(it) as _));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= limit {
            child.kill().ok();
            child.wait()?;
            // The readers end once whatever Git started lets go of the pipes.
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(50));
    };
    let joined = |reader: thread::JoinHandle<Vec<u8>>| reader.join().unwrap_or_default();
    Ok(Some(Output {
        status,
        stdout: joined(stdout),
        stderr: joined(stderr),
    }))
}
