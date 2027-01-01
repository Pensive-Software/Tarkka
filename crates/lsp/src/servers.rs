//! The servers Tarkka knows how to start.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServerKind {
    RustAnalyzer,
    TsGo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ServerCommand {
    /// The folder it's installed in, which it may read.
    pub folder: PathBuf,
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// The languages a server analyzes.
pub(crate) struct Languages {
    /// Their IDs in the registry.
    pub ids: &'static [&'static str],
    /// The key of their page in Settings, which servers for the same languages share.
    pub group: &'static str,
    /// The name of their page in Settings.
    pub group_name: &'static str,
    /// For what the user reads, such as "Couldn't set up JavaScript/TypeScript support".
    pub label: &'static str,
}

impl ServerKind {
    pub const ALL: [Self; 2] = [Self::RustAnalyzer, Self::TsGo];

    /// Its executable's name, which is also its provider ID.
    pub fn program(self) -> &'static str {
        match self {
            Self::RustAnalyzer => "rust-analyzer",
            Self::TsGo => "tsgo",
        }
    }

    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.program() == id)
    }

    pub fn languages(self) -> &'static Languages {
        match self {
            Self::RustAnalyzer => &Languages {
                ids: &["rust"],
                group: "rust",
                group_name: "Rust",
                label: "Rust",
            },
            Self::TsGo => &Languages {
                ids: &["typescript", "tsx", "javascript"],
                group: "typescript",
                group_name: "JavaScript and TypeScript",
                label: "JavaScript/TypeScript",
            },
        }
    }

    /// How to run it from `folder`, where `executable` is.
    pub fn command(self, folder: PathBuf, executable: &str) -> ServerCommand {
        ServerCommand {
            program: folder.join(executable),
            folder,
            args: match self {
                Self::RustAnalyzer => vec![],
                Self::TsGo => vec!["--lsp".into(), "--stdio".into()],
            },
        }
    }
}
