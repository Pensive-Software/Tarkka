//! What a half of the main view holds: its tabs, the editor that shows them, and the state of the
//! file the editor shows.

use components::ConfirmState;
use gpui::{AppContext, Context, Entity, Subscription, Task, Window};
use model::FileKey;
use settings::Scope;

use super::{MainView, tabs::Tabs};
use crate::editor::{ConflictStep, Editor};

pub(in crate::project) struct Half {
    /// The files and other things open in the half, and which one shows.
    pub tabs: Tabs,
    pub editor: Entity<Editor>,
    pub _editor_subscriptions: [Subscription; 3],
    /// A symbol of the selected file, picked in the symbol layout.
    pub selected_symbol: Option<usize>,
    /// The conflicted file a step between conflicts is on its way into, and which end of it to
    /// land on once it's open.
    pub entering_conflicts: Option<(FileKey, ConflictStep)>,
    /// Waits for the file being marked resolved to save, so it's staged as edited.
    pub resolving: Option<Subscription>,
    /// How many stray markers Mark resolved asks about leaving in the file, until its second click.
    pub leaving_markers: Option<usize>,
    /// Where Delete is in its two clicks, for a selected file one side deleted.
    pub delete_file: ConfirmState,
    /// The conflicted file whose two sides the editor has or is being read, and the read.
    pub conflict_sides: Option<(FileKey, Task<()>)>,
    /// The last file whose sides were read, whether or not the read succeeded.
    pub conflict_sides_read: Option<FileKey>,
}

impl Half {
    /// A half with no tabs, and an editor that shows nothing yet.
    pub fn new(scope: Scope, window: &mut Window, cx: &mut Context<MainView>) -> Self {
        let editor = cx.new(|cx| Editor::new(scope, window, cx));
        let editor_subscriptions = MainView::follow_editor(&editor, cx);
        Self {
            tabs: Tabs::default(),
            editor,
            _editor_subscriptions: editor_subscriptions,
            selected_symbol: None,
            entering_conflicts: None,
            resolving: None,
            leaving_markers: None,
            delete_file: ConfirmState::Idle,
            conflict_sides: None,
            conflict_sides_read: None,
        }
    }
}
