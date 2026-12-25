//! Tarkka's own commands, as the palette lists them.

use std::path::Path;

use components::IconName;
use gpui::{Keymap, SharedString};
use model::Changes;

use super::{Action, Keyword, PaletteEvent};
use crate::{
    project::{Control, DiscardVerb},
    root::{GoToLine, OpenFolder, OpenSettings, SwitchBranch},
    shortcut::shortcut_in,
};

pub(crate) struct Command {
    pub icon: IconName,
    pub name: SharedString,
    /// The keys bound to it, read from the keymap.
    pub kbd: Option<SharedString>,
    pub group: &'static str,
    pub action: Action,
}

/// Where a command shows when the field is empty. Settings shows nowhere until it's searched for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Listed {
    /// On the landing screen, under Start.
    Start,
    /// In a project window, under the projects.
    Project,
    /// Only in the Commands tab.
    Tab,
    /// Only when the query matches it.
    Searched,
}

/// Most commands answer with a notice until their feature lands. Git's are listed when the
/// worktree's `changes` allow them, or before they're read. While something is left to finish,
/// Merge gives way to Abort. Discard is offered for `open_file`, the uncommitted file the window
/// shows, and for every file.
pub(crate) fn commands(
    current_branch: Option<&SharedString>,
    changes: Option<&Changes>,
    open_file: Option<&Path>,
    keymap: &Keymap,
) -> Vec<(Listed, Command)> {
    let command = |icon, name: &str, keys: Option<&dyn gpui::Action>, group, action| Command {
        icon,
        name: name.to_string().into(),
        kbd: keys.and_then(|keys| shortcut_in(keymap, keys)),
        group,
        action,
    };
    let mut commands = Vec::new();
    if let Some(branch) = current_branch {
        commands.extend([
            (
                Listed::Project,
                command(
                    IconName::GitBranch,
                    "Switch branch…",
                    Some(&SwitchBranch),
                    "Git",
                    Action::Narrow(Keyword::Branch),
                ),
            ),
            (
                Listed::Project,
                command(
                    IconName::GitMerge,
                    &format!("Merge into {branch}…"),
                    None,
                    "Git",
                    Action::Narrow(Keyword::Merge),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::GitCommitHorizontal,
                    "Commit…",
                    None,
                    "Git",
                    Action::Emit(PaletteEvent::Commit),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::GitCommitHorizontal,
                    "Amend last commit…",
                    None,
                    "Git",
                    Action::Emit(PaletteEvent::Amend),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::RotateCcw,
                    "Undo last commit",
                    None,
                    "Git",
                    Action::Emit(PaletteEvent::UndoCommit),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::RefreshCw,
                    "Fetch",
                    None,
                    "Git",
                    Action::Emit(PaletteEvent::Sync(Control::Fetch)),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::ArrowDownToLine,
                    "Pull",
                    None,
                    "Git",
                    Action::Emit(PaletteEvent::Sync(Control::Pull)),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::ArrowUpFromLine,
                    "Push",
                    None,
                    "Git",
                    Action::Emit(PaletteEvent::Sync(Control::Push)),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::File,
                    "New file…",
                    // Ctrl N makes a branch while the palette is open, so it isn't shown here.
                    None,
                    "Files",
                    Action::Emit(PaletteEvent::NewFile),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::CornerDownRight,
                    "Go to line…",
                    Some(&GoToLine),
                    "Editor",
                    Action::Narrow(Keyword::Line),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::Archive,
                    "Stash changes",
                    None,
                    "Git",
                    Action::Emit(PaletteEvent::Stash),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::ArchiveRestore,
                    "Restore stash…",
                    None,
                    "Git",
                    Action::Narrow(Keyword::Stash),
                ),
            ),
            (
                Listed::Tab,
                command(
                    IconName::FolderGit2,
                    "Worktrees…",
                    None,
                    "Git",
                    Action::Narrow(Keyword::Worktree),
                ),
            ),
        ]);
    }
    let open_file = open_file.and_then(|path| changes?.file(path));
    if let Some(file) = open_file {
        let verb = DiscardVerb::of(file);
        let discard = Action::Emit(PaletteEvent::Discard(Some(file.path.clone())));
        let name = verb.command(&file.name());
        commands.push((
            Listed::Tab,
            command(verb.icon(), &name, None, "Git", discard),
        ));
    }
    if changes.is_some_and(|changes| !changes.uncommitted.is_empty()) {
        commands.push((
            Listed::Tab,
            command(
                IconName::RotateCcw,
                "Discard all changes",
                None,
                "Git",
                Action::Emit(PaletteEvent::Discard(None)),
            ),
        ));
    }
    // Abort takes Merge's place, and a merge can be left to finish on a detached head too, as
    // a rebase always is.
    let unfinished = changes.and_then(|changes| changes.in_progress.as_ref());
    if let Some(unfinished) = unfinished {
        let abort = command(
            IconName::RotateCcw,
            &format!("Abort {}", unfinished.name()),
            None,
            "Git",
            Action::Emit(PaletteEvent::AbortMerge),
        );
        let merge = Action::Narrow(Keyword::Merge);
        match commands.iter().position(|(_, it)| it.action == merge) {
            Some(index) => commands[index] = (Listed::Project, abort),
            None => commands.insert(0, (Listed::Project, abort)),
        }
    }
    let start = if current_branch.is_some() {
        Listed::Tab
    } else {
        Listed::Start
    };
    commands.extend([
        (
            start,
            command(
                IconName::Folder,
                "Open folder…",
                Some(&OpenFolder),
                "Projects",
                Action::Emit(PaletteEvent::OpenFolder),
            ),
        ),
        (
            if current_branch.is_some() {
                Listed::Project
            } else {
                Listed::Start
            },
            command(
                IconName::Download,
                "Clone repository…",
                None,
                "Projects",
                Action::Narrow(Keyword::Clone),
            ),
        ),
        (
            start,
            command(
                IconName::Plus,
                "New repository…",
                None,
                "Projects",
                Action::Narrow(Keyword::New),
            ),
        ),
        (
            Listed::Searched,
            command(
                IconName::Settings,
                "Settings",
                Some(&OpenSettings),
                "Tarkka",
                Action::Emit(PaletteEvent::OpenSettings { at: None }),
            ),
        ),
    ]);
    let allows = |rule: fn(&Changes) -> bool| changes.is_none_or(rule);
    commands.retain(|(_, command)| match command.action {
        Action::Narrow(Keyword::Branch) => allows(Changes::can_switch),
        Action::Narrow(Keyword::Merge) | Action::Emit(PaletteEvent::Sync(Control::Pull)) => {
            allows(Changes::can_merge)
        }
        Action::Emit(PaletteEvent::Stash | PaletteEvent::Discard(_)) => {
            allows(Changes::offers_stash)
        }
        Action::Emit(PaletteEvent::Amend) => allows(Changes::can_rewrite),
        Action::Emit(PaletteEvent::UndoCommit) => allows(Changes::can_undo_commit),
        Action::Narrow(Keyword::Stash) => allows(Changes::can_apply_stash),
        _ => true,
    });
    commands
}

#[cfg(test)]
mod tests;
