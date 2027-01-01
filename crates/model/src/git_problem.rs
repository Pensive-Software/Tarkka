//! Why the Git on this machine can't run Tarkka's commands, and what the user can do about it.

use std::{fmt, path::PathBuf};

use crate::{Detail, Fix, FixStep};

/// A Git release, compared by its numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl GitVersion {
    /// The oldest Git with everything the git backend relies on. The newest of it arrived in 2.37:
    /// a stash popped with conflicts leaves `AUTO_MERGE`, as a merge does, until they're committed.
    pub const MINIMUM: Self = Self::new(2, 37, 0);

    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }
}

/// As Git's release notes write it, without a patch of zero: 2.36, 2.34.1.
impl fmt::Display for GitVersion {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)?;
        if self.patch != 0 {
            write!(f, ".{}", self.patch)?;
        }
        Ok(())
    }
}

/// Which install instructions to give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Windows,
    /// Also the BSDs, which git-scm.com's Linux page covers.
    Linux,
}

impl Platform {
    /// The one Tarkka was built for.
    pub const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::MacOs
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Linux
    };
}

/// Why Tarkka can't use the Git it looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitProblem {
    /// No `git` in any of the places Tarkka looks.
    Missing,
    /// A `git` whose `git version` failed, such as macOS's own once the command line tools it
    /// runs are gone.
    Broken {
        path: PathBuf,
        reason: String,
    },
    TooOld {
        path: PathBuf,
        version: GitVersion,
    },
}

impl GitProblem {
    pub fn title(&self) -> String {
        match self {
            GitProblem::Missing => "Couldn't find Git".into(),
            GitProblem::Broken { .. } => "Git won't run".into(),
            GitProblem::TooOld { version, .. } => format!("Git {version} is too old"),
        }
    }

    /// What was found, then what to do about it on `platform`.
    pub fn detail(&self, platform: Platform) -> Detail {
        let minimum = GitVersion::MINIMUM;
        let text = match self {
            GitProblem::Missing => format!("Tarkka needs Git {minimum} or newer."),
            GitProblem::Broken { path, reason } => {
                format!("{} didn't work: {}.", path.display(), first_line(reason))
            }
            GitProblem::TooOld { path, version } => format!(
                "Tarkka needs Git {minimum} or newer, and {} is {version}.",
                path.display()
            ),
        };
        Detail {
            plain: false,
            text: text.into(),
            fixes: self.fixes(platform),
        }
    }

    /// The title and detail in one, with the instructions for the platform Tarkka was built for.
    /// It goes under the title of whatever Git was wanted for.
    pub(crate) fn explained(&self) -> Detail {
        let detail = self.detail(Platform::CURRENT);
        Detail {
            plain: false,
            text: format!("{}. {}", self.title(), detail.text).into(),
            ..detail
        }
    }

    /// The next steps on `platform`, from git-scm.com's install pages.
    fn fixes(&self, platform: Platform) -> Vec<Fix> {
        let outdated = matches!(self, GitProblem::TooOld { .. });
        let fix = |name: &'static str, about: &'static str, how: &'static str, step| Fix {
            name: name.into(),
            about: about.into(),
            how: how.into(),
            step,
        };
        let run = |commands: &[&'static str]| {
            let commands = commands.iter().map(|&command| command.into());
            Some(FixStep::Run(commands.collect()))
        };
        let open = |address: &'static str| Some(FixStep::Open(address.into()));
        match platform {
            Platform::MacOs => {
                let homebrew = fix(
                    "Homebrew",
                    "The newest Git, if you use Homebrew",
                    "With Homebrew, run:",
                    run(&["brew install git"]),
                );
                let tools = "Command Line Tools";
                if outdated {
                    let apple = fix(
                        tools,
                        "Apple's own Git. Update them in System Settings.",
                        "Or update Apple's command line tools.",
                        None,
                    );
                    vec![homebrew, apple]
                } else {
                    let apple = fix(
                        tools,
                        "Apple's own Git, with nothing to install first",
                        "For Apple's Git, run:",
                        run(&["xcode-select --install"]),
                    );
                    vec![apple, homebrew]
                }
            }
            Platform::Windows => vec![
                if outdated {
                    fix(
                        "Git for Windows",
                        "Updates the one you have",
                        "Run:",
                        run(&["git update-git-for-windows"]),
                    )
                } else {
                    fix(
                        "WinGet",
                        "Comes with Windows",
                        "Run:",
                        run(&["winget install --id Git.Git -e --source winget"]),
                    )
                },
                fix(
                    "Installer",
                    "Lets you choose what's installed",
                    "Or download it from:",
                    open("git-scm.com/install/windows"),
                ),
            ],
            Platform::Linux => vec![
                if outdated {
                    fix(
                        "Ubuntu",
                        "Adds Git's own packages, since Ubuntu's can be older",
                        "On Ubuntu, run:",
                        run(&[
                            "sudo add-apt-repository ppa:git-core/ppa",
                            "sudo apt update && sudo apt install git",
                        ]),
                    )
                } else {
                    fix(
                        "Ubuntu",
                        "From Ubuntu's own packages",
                        "On Ubuntu, run:",
                        run(&["sudo apt install git"]),
                    )
                },
                fix(
                    "Other systems",
                    "The command for each one",
                    "For other systems, see:",
                    open("git-scm.com/install/linux"),
                ),
            ],
        }
    }
}

/// The first line of `reason` with text on it, cut to fit in a notice and without a closing
/// period, since the detail adds its own.
fn first_line(reason: &str) -> String {
    const LONGEST: usize = 120;
    let line = reason
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .trim_end_matches('.');
    match line.char_indices().nth(LONGEST) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.to_owned(),
    }
}

impl fmt::Display for GitProblem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.explained().fmt(f)
    }
}

impl std::error::Error for GitProblem {}

#[cfg(test)]
mod tests;
