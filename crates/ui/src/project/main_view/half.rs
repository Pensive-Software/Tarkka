//! What a half of the main view holds: its tabs and the editor that shows them.

use gpui::{AppContext, Context, Entity, Subscription, Window};
use settings::Scope;

use super::{MainView, tabs::Tabs};
use crate::editor::Editor;

pub(in crate::project) struct Half {
    pub tabs: Tabs,
    pub editor: Entity<Editor>,
    pub _editor_subscriptions: [Subscription; 2],
}

impl Half {
    pub fn new(scope: Scope, window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let editor = cx.new(|cx| Editor::new(scope, window, cx));
        let editor_subscriptions = MainView::follow_editor(&editor, cx);
        Self {
            tabs: Tabs::default(),
            editor,
            _editor_subscriptions: editor_subscriptions,
        }
    }
}
