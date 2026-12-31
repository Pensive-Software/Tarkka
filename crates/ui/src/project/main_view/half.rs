//! What a half of the main view holds: its tabs and the editor that shows them.

use gpui::{AppContext, Context, Entity, Subscription, Window};

use super::{MainView, tabs::Tabs};
use crate::{editor::Editor, project::shown_worktree::ShownWorktree};

pub(super) struct Half {
    pub tabs: Tabs,
    pub editor: Entity<Editor>,
    pub _editor_subscriptions: [Subscription; 2],
}

impl Half {
    pub fn new(worktree: &ShownWorktree, window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let (projects, path) = (worktree.projects.clone(), worktree.path.clone());
        let editor =
            cx.new(|cx| Editor::new(worktree.scope(), window, cx).blames(projects, path, cx));
        let editor_subscriptions = MainView::follow_editor(&editor, cx);
        Self {
            tabs: Tabs::default(),
            editor,
            _editor_subscriptions: editor_subscriptions,
        }
    }
}
