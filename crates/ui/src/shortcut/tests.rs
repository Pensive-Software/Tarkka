use gpui::{KeyBinding, actions};

use super::*;

actions!(test, [Copy, Commit, Unbound]);

#[test]
fn a_label_names_each_modifier_then_the_key() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-shift-c", Copy, None),
        KeyBinding::new("ctrl-enter", Commit, None),
    ]);
    assert_eq!(shortcut_in(&keymap, &Copy).as_deref(), Some("Ctrl Shift C"));
    assert_eq!(shortcut_in(&keymap, &Commit).as_deref(), Some("Ctrl Enter"));
    assert_eq!(shortcut_in(&keymap, &Unbound), None);
}

#[test]
fn the_binding_added_last_wins() {
    let keymap = Keymap::new(vec![
        KeyBinding::new("ctrl-c", Copy, None),
        KeyBinding::new("escape", Copy, None),
    ]);
    assert_eq!(shortcut_in(&keymap, &Copy).as_deref(), Some("Esc"));
}
