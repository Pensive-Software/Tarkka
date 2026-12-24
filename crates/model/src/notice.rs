//! What Tarkka tells the user about how something went, and whose fault a failure was.

use std::fmt;

use gpui::SharedString;

use crate::GitProblem;

/// From good news to a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Success,
    Warning,
    Error,
}

/// Where a problem came from, so a gap in the sample data never reads as a bug in the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The interface itself, such as a button with nothing behind it yet.
    Ui,
    Git,
    Config,
    /// A language server, or starting one.
    Language,
    /// A terminal's shell, or starting one.
    Terminal,
    /// A fake backend with no sample data for what was asked.
    Fixture,
}

impl Origin {
    /// The word on its tag.
    pub fn label(self) -> &'static str {
        match self {
            Origin::Ui => "UI",
            Origin::Git => "Git",
            Origin::Config => "Config",
            Origin::Language => "Language",
            Origin::Terminal => "Terminal",
            Origin::Fixture => "Fixture",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub severity: Severity,
    pub origin: Origin,
    pub title: SharedString,
    pub detail: Option<Detail>,
}

/// What a notice says under its title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    /// A second line, such as the error's message.
    pub text: SharedString,
    /// What the user can do about it.
    pub fixes: Vec<Fix>,
}

/// One way to fix a problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// What to do, such as "On Ubuntu, run:".
    pub how: SharedString,
    /// The commands or addresses `how` leads to. Empty when it says everything.
    pub lines: Vec<SharedString>,
}

impl From<SharedString> for Detail {
    fn from(text: SharedString) -> Self {
        Self {
            text,
            fixes: Vec::new(),
        }
    }
}

impl From<String> for Detail {
    fn from(text: String) -> Self {
        SharedString::from(text).into()
    }
}

impl From<&'static str> for Detail {
    fn from(text: &'static str) -> Self {
        SharedString::from(text).into()
    }
}

/// As plain text, with each part of a fix on its own line.
impl fmt::Display for Detail {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.text)?;
        for fix in &self.fixes {
            write!(f, "\n{}", fix.how)?;
            for line in &fix.lines {
                write!(f, "\n{line}")?;
            }
        }
        Ok(())
    }
}

impl Notice {
    /// An error from `error`, blamed on `origin` unless the error is a [`FixtureGap`].
    pub fn failed(title: impl Into<SharedString>, origin: Origin, error: &anyhow::Error) -> Self {
        Self {
            severity: Severity::Error,
            origin: if error.is::<FixtureGap>() {
                Origin::Fixture
            } else {
                origin
            },
            title: title.into(),
            detail: Some(match error.downcast_ref::<GitProblem>() {
                Some(problem) => problem.explained(),
                None => format!("{error:#}").into(),
            }),
        }
    }

    /// Good news from `origin`, such as "Pushed".
    pub fn done(title: impl Into<SharedString>, origin: Origin) -> Self {
        Self {
            severity: Severity::Success,
            origin,
            title: title.into(),
            detail: None,
        }
    }

    /// A warning about how a control was used, such as committing with nothing staged.
    pub fn hint(title: impl Into<SharedString>) -> Self {
        Self {
            severity: Severity::Warning,
            origin: Origin::Ui,
            title: title.into(),
            detail: None,
        }
    }

    /// A warning that `action` has no handler yet, such as "Push isn't wired up yet".
    pub fn not_wired(action: &str) -> Self {
        Self {
            severity: Severity::Warning,
            origin: Origin::Ui,
            title: format!("{action} isn't wired up yet").into(),
            detail: None,
        }
    }
}

/// What a fake backend returns when its sample data has nothing for what was asked, so the
/// failure is blamed on the fixtures rather than on Git or the interface.
#[derive(Debug)]
pub struct FixtureGap(pub String);

impl fmt::Display for FixtureGap {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FixtureGap {}
