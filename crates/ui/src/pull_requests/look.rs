//! The icon and color a filter shows in the panel, and the ones a person can pick from.

use components::{Icon, IconName};
use theme::{ColorRole, ThemeColors};

pub const ICONS: &[IconName] = &[
    IconName::Filter,
    IconName::Folder,
    IconName::FileDiff,
    IconName::Tag,
    IconName::User,
    IconName::Eye,
    IconName::Inbox,
    IconName::MessageSquare,
    IconName::Star,
    IconName::Flag,
    IconName::Bookmark,
    IconName::Heart,
    IconName::Bug,
    IconName::Zap,
    IconName::Flame,
    IconName::Sparkles,
    IconName::Rocket,
    IconName::Wrench,
    IconName::Shield,
    IconName::Box,
    IconName::FlaskConical,
    IconName::BookOpen,
    IconName::Globe,
    IconName::Clock,
];

pub const COLORS: &[ColorRole] = &[
    |colors| colors.text_muted,
    |colors| colors.accent_fg,
    |colors| colors.diff_added,
    |colors| colors.diff_modified,
    |colors| colors.syntax.number,
    |colors| colors.diff_removed,
    |colors| colors.syntax.keyword,
    |colors| colors.syntax.operator,
];

pub const GRAY: usize = 0;
pub const BLUE: usize = 1;
pub const GREEN: usize = 2;
pub const AMBER: usize = 3;
pub const ORANGE: usize = 4;
pub const PURPLE: usize = 6;
pub const CYAN: usize = 7;

/// An icon in one of [`COLORS`], by its index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub icon: IconName,
    pub color: usize,
}

impl Look {
    pub const fn new(icon: IconName, color: usize) -> Self {
        Self { icon, color }
    }

    pub fn icon(self, colors: &ThemeColors) -> Icon {
        Icon::new(self.icon).color(COLORS[self.color](colors))
    }
}

/// The ones nobody can change: All open's, For you's and that of the person's own pull requests.
pub const ALL_OPEN: Look = Look::new(IconName::GitPullRequest, GREEN);
pub const FOR_YOU: Look = Look::new(IconName::Inbox, BLUE);
pub const YOURS: Look = Look::new(IconName::User, GRAY);
