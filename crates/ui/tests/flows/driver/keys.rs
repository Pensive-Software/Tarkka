//! Every shortcut a flow presses, named once, so a key that moves changes here alone.

/// A shortcut, by what it does. `secondary-` is Cmd on macOS and Ctrl elsewhere, as the app's
/// bindings read it.
#[derive(Clone, Copy, Debug)]
pub enum Key {
    OpenPalette,
    OpenSettings,
    OpenFolder,
    SwitchBranch,
    GoToLine,
    /// In a terminal, stops what runs.
    Interrupt,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    /// Enter: picks the selected row, answers yes, or starts a line in a field that takes several.
    Confirm,
    /// Escape: closes what's on top, or answers Not now.
    Dismiss,
    Up,
    Down,
    #[cfg(feature = "mocks")]
    Right,
    Backspace,
    NextTab,
    /// In a form, the next field.
    NextField,
    /// In a form, the field before.
    PreviousField,
    /// In a project, the Files panel's filter.
    FilterFiles,
    /// In a project with the Changes panel open, the search over its commits.
    SearchCommits,
    /// In the palette, a branch named after what's typed.
    CreateBranch,
    /// In the palette, the selected row's other action, such as showing a setting in Settings.
    /// In a dialog that shows it, goes ahead.
    ConfirmSecondary,
    /// In the palette, the selected row's trash.
    DeleteRow,
    /// In a text field, selects all of it.
    SelectAll,
    /// In an editor, takes back the last edit. On the conflict screen, the last answer.
    Undo,
    /// In a project, commits what's staged with the message typed.
    Commit,
    /// In a project, copies the path of the file the pointer rests on.
    CopyPath,
    /// In a project, turns blame on or off.
    ToggleBlame,
    /// In a project, a row in the Files panel to name a new file in.
    NewFile,
    /// In the editor, the next conflict, in this file or the next conflicted one.
    NextConflict,
    /// In the editor, the conflict before, in this file or the conflicted one before.
    PreviousConflict,
    /// On a page of changes, the next change to read. On the conflict screen, the next conflict.
    StepForward,
    /// On the conflict screen, the conflict before. On a page, a screen up.
    StepBack,
    /// On a page, its end.
    PageEnd,
    /// In a project, lists what showed most recently, or goes one further back in that list. Ctrl
    /// stays held until [`super::Window::let_go`].
    NextView,
    /// The other way through that list.
    PreviousView,
    /// Escape while Ctrl is held.
    DismissHoldingCtrl,
    /// The mock browser, from anywhere, and back to it from a mock.
    #[cfg(feature = "mocks")]
    ViewMocks,
    /// With a mock open, the one after it.
    #[cfg(feature = "mocks")]
    NextMock,
    /// With a mock open, the one before it.
    #[cfg(feature = "mocks")]
    PreviousMock,
}

impl Key {
    pub(super) fn keystrokes(self) -> &'static str {
        match self {
            Key::OpenPalette => "secondary-k",
            Key::OpenSettings => "secondary-,",
            Key::OpenFolder => "secondary-o",
            Key::SwitchBranch => "secondary-b",
            Key::GoToLine => "ctrl-g",
            Key::Interrupt => "ctrl-c",
            Key::ZoomIn => "secondary-=",
            Key::ZoomOut => "secondary--",
            Key::ResetZoom => "secondary-0",
            Key::Confirm => "enter",
            Key::Dismiss => "escape",
            Key::Up => "up",
            Key::Down => "down",
            #[cfg(feature = "mocks")]
            Key::Right => "right",
            Key::Backspace => "backspace",
            Key::NextTab => "tab",
            Key::NextField => "tab",
            Key::PreviousField => "shift-tab",
            Key::FilterFiles => "secondary-p",
            Key::SearchCommits => "secondary-f",
            Key::CreateBranch => "secondary-n",
            Key::ConfirmSecondary => "secondary-enter",
            Key::DeleteRow => "shift-delete",
            Key::SelectAll => "secondary-a",
            Key::Undo => "secondary-z",
            Key::Commit => "secondary-enter",
            Key::CopyPath => "secondary-shift-c",
            Key::ToggleBlame => "secondary-alt-b",
            Key::NewFile => "secondary-n",
            Key::NextConflict => "f7",
            Key::StepForward => "space",
            Key::StepBack => "shift-space",
            Key::PageEnd => "end",
            Key::PreviousConflict => "shift-f7",
            Key::NextView => "ctrl-tab",
            Key::PreviousView => "ctrl-shift-tab",
            Key::DismissHoldingCtrl => "ctrl-escape",
            #[cfg(feature = "mocks")]
            Key::ViewMocks => "secondary-shift-m",
            #[cfg(feature = "mocks")]
            Key::NextMock => "secondary-shift-pagedown",
            #[cfg(feature = "mocks")]
            Key::PreviousMock => "secondary-shift-pageup",
        }
    }
}
