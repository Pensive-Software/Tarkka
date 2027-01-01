//! A bundled icon, tinted like text.

use gpui::{
    App, Hsla, InteractiveElement as _, IntoElement, RenderOnce, SharedString, Styled, Window,
    prelude::FluentBuilder as _, svg,
};
use strum::{IntoStaticStr, VariantArray};
use theme::{ActiveTheme, Dp, IconSize};

use crate::Tone;

/// A Lucide icon, named as Lucide names it, a language's logo from Simple Icons, or a window
/// control, which are drawn to match each other in size where Lucide's minus, square and x don't.
/// Each one is a file in `assets/icons`, and each logo one in `assets/icons/languages`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray, IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum IconName {
    Archive,
    ArchiveRestore,
    ArrowDown,
    ArrowDownToLine,
    ArrowLeft,
    ArrowRight,
    ArrowRightLeft,
    ArrowUp,
    ArrowUpFromLine,
    ArrowUpRight,
    Bell,
    BookOpen,
    Bookmark,
    Box,
    Braces,
    Bug,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronsDownUp,
    ChevronsLeft,
    ChevronsRight,
    ChevronsUpDown,
    CircleCheck,
    CircleHelp,
    CircleHelpFilled,
    CircleX,
    ClipboardPaste,
    Clock,
    Cloud,
    #[strum(serialize = "columns-2")]
    Columns2,
    Command,
    Copy,
    CornerDownRight,
    Download,
    Ellipsis,
    Eye,
    File,
    FileCode,
    FileCog,
    FileDiff,
    FileImage,
    FileLock,
    FileTerminal,
    FileText,
    Files,
    Filter,
    Flag,
    Flame,
    FlaskConical,
    FoldVertical,
    Folder,
    #[strum(serialize = "folder-git-2")]
    FolderGit2,
    FolderOpen,
    GitBranch,
    GitCommitHorizontal,
    GitMerge,
    GitPullRequest,
    GitPullRequestClosed,
    GitPullRequestDraft,
    Globe,
    Hash,
    Heart,
    History,
    Inbox,
    Layers,
    List,
    ListTree,
    LoaderCircle,
    LocateFixed,
    MessageSquare,
    MessageSquareCheck,
    MessageSquareWarning,
    Minus,
    Palette,
    PanelLeft,
    Pencil,
    Play,
    Plus,
    RefreshCw,
    Reply,
    Rocket,
    RotateCcw,
    #[strum(serialize = "rows-2")]
    Rows2,
    #[strum(serialize = "rows-3")]
    Rows3,
    Scissors,
    ScrollText,
    Search,
    SearchX,
    Send,
    Settings,
    Shield,
    ShieldOff,
    Sparkles,
    Square,
    SquareTerminal,
    Star,
    Tag,
    #[strum(serialize = "trash-2")]
    Trash2,
    TriangleAlert,
    #[strum(serialize = "undo-2")]
    Undo2,
    User,
    Wrench,
    Zap,
    WindowClose,
    WindowMaximize,
    WindowMinimize,
    X,

    #[strum(serialize = "languages/git")]
    Git,
    #[strum(serialize = "languages/go")]
    Go,
    #[strum(serialize = "languages/javascript")]
    JavaScript,
    #[strum(serialize = "languages/json")]
    Json,
    #[strum(serialize = "languages/markdown")]
    Markdown,
    #[strum(serialize = "languages/python")]
    Python,
    #[strum(serialize = "languages/rust")]
    Rust,
    #[strum(serialize = "languages/toml")]
    Toml,
    #[strum(serialize = "languages/typescript")]
    TypeScript,
}

impl IconName {
    pub fn path(self) -> SharedString {
        format!("icons/{}.svg", <&str>::from(self)).into()
    }

    /// A language's logo, which fills its box edge to edge where Lucide's icons leave a margin.
    pub fn is_logo(self) -> bool {
        <&str>::from(self).starts_with("languages/")
    }
}

#[derive(Clone, IntoElement)]
pub struct Icon {
    name: IconName,
    size: Size,
    color: Option<Hsla>,
    marks: Option<(SharedString, Tone)>,
}

/// An icon's size: one that follows the density, or an exact one.
#[derive(Clone, Copy)]
pub(crate) enum Size {
    Density(IconSize),
    Exact(Dp),
}

impl Size {
    pub(crate) fn resolve(self, cx: &App) -> Dp {
        match self {
            Size::Density(size) => cx.density().icon(size),
            Size::Exact(size) => size,
        }
    }
}

impl Icon {
    /// A large icon in `text_muted`.
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            size: Size::Density(IconSize::Large),
            color: None,
            marks: None,
        }
    }

    /// A size that follows the density.
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = Size::Density(size);
        self
    }

    /// An exact size, for an icon sized by its own layout or one that stays put in every density.
    pub fn exact_size(mut self, size: Dp) -> Self {
        self.size = Size::Exact(size);
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Says, to a test, that it shows how `control`'s last use went.
    pub(crate) fn marks(mut self, control: SharedString, tone: Tone) -> Self {
        self.marks = Some((control, tone));
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        svg()
            .path(self.name.path())
            .size(self.size.resolve(cx))
            .flex_none()
            .text_color(self.color.unwrap_or(cx.theme().colors.text_muted))
            .when_some(self.marks, |svg, (control, tone)| {
                svg.debug_selector(|| format!("outcome:{control}:{tone:?}"))
            })
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

#[cfg(test)]
mod tests;
