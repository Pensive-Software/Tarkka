//! Which settings a read or an edit goes through: everyone's, or one project's over them.

use std::collections::HashMap;

use gpui::{App, Global, Window, WindowId};

/// A project open in the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectId(pub usize);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    #[default]
    Everywhere,
    /// A project's settings, over everyone's.
    Project(ProjectId),
}

/// Where a control's edits go. The palette changes a setting wherever its value comes from, which
/// can be everyone's file while it shows a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditTarget {
    /// Whose value and choices the control shows.
    pub shown: Scope,
    /// Whose file an edit changes.
    pub edited: Scope,
}

impl From<Scope> for EditTarget {
    fn from(scope: Scope) -> Self {
        Self {
            shown: scope,
            edited: scope,
        }
    }
}

#[derive(Default)]
struct WindowScopes(HashMap<WindowId, Scope>);

impl Global for WindowScopes {}

impl Scope {
    /// The scope of the project `window` shows, or everyone's while it shows none.
    pub fn of(window: &Window, cx: &App) -> Self {
        cx.try_global::<WindowScopes>()
            .and_then(|scopes| scopes.0.get(&window.window_handle().window_id()))
            .copied()
            .unwrap_or_default()
    }

    /// Makes this the scope of the project `window` shows, until the window closes. Its root view
    /// sets it whenever the project changes and each time it draws.
    pub fn show_in(self, window: &Window, cx: &mut App) {
        let id = window.window_handle().window_id();
        let Some(scopes) = cx.try_global::<WindowScopes>() else {
            cx.on_window_closed(|cx, id| {
                cx.global_mut::<WindowScopes>().0.remove(&id);
            })
            .detach();
            cx.set_global(WindowScopes(HashMap::from([(id, self)])));
            return;
        };
        if scopes.0.get(&id) != Some(&self) {
            cx.global_mut::<WindowScopes>().0.insert(id, self);
        }
    }

    pub fn shown(cx: &App) -> impl Iterator<Item = Scope> + '_ {
        cx.try_global::<WindowScopes>()
            .into_iter()
            .flat_map(|scopes| scopes.0.values().copied())
    }
}

#[cfg(test)]
mod tests;
