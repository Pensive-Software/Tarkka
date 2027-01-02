use super::*;

fn sent(keys: &'static str) -> Option<String> {
    let keystroke = Keystroke::parse(keys).unwrap();
    bytes(&keystroke, false).map(|bytes| String::from_utf8(bytes).unwrap())
}

#[test]
fn typed_characters_are_sent_as_they_are() {
    let keystroke = Keystroke {
        key_char: Some("é".into()),
        ..Keystroke::parse("e").unwrap()
    };
    assert_eq!(bytes(&keystroke, false), Some("é".as_bytes().to_vec()));
    assert_eq!(sent("enter").as_deref(), Some("\r"));
    assert_eq!(sent("backspace").as_deref(), Some("\x7f"));
}

#[test]
fn ctrl_letters_are_control_characters() {
    assert_eq!(sent("ctrl-c").as_deref(), Some("\x03"));
    assert_eq!(sent("ctrl-d").as_deref(), Some("\x04"));
    assert_eq!(sent("ctrl-[").as_deref(), Some("\x1b"));
    assert_eq!(sent("ctrl-space").as_deref(), Some("\0"));
}

#[test]
fn arrows_follow_the_cursor_mode_and_modifiers() {
    assert_eq!(sent("up").as_deref(), Some("\x1b[A"));
    let up = Keystroke::parse("up").unwrap();
    assert_eq!(bytes(&up, true), Some(b"\x1bOA".to_vec()));
    assert_eq!(sent("ctrl-left").as_deref(), Some("\x1b[1;5D"));
    assert_eq!(sent("shift-pageup").as_deref(), Some("\x1b[5;2~"));
    assert_eq!(sent("f5").as_deref(), Some("\x1b[15~"));
}

#[test]
fn alt_sends_escape_first() {
    assert_eq!(sent("alt-b").as_deref(), Some("\x1bb"));
    assert_eq!(sent("alt-backspace").as_deref(), Some("\x1b\x7f"));
}

#[test]
fn the_app_keeps_cmd_and_ctrl_shift_characters() {
    assert_eq!(sent("cmd-v"), None);
    assert_eq!(sent("ctrl-shift-c"), None);
    assert_eq!(sent("ctrl-shift-left").as_deref(), Some("\x1b[1;6D"));
}

#[test]
fn under_shell_first_the_shell_gets_ctrl_keys_but_ctrl_tab_and_ctrl_shift_characters() {
    let shell_first = |keys: &'static str| shell_first(&Keystroke::parse(keys).unwrap());
    for keys in [
        "ctrl-p",
        "ctrl-enter",
        "ctrl-,",
        "ctrl-0",
        "ctrl-shift-left",
    ] {
        assert!(shell_first(keys), "{keys}");
    }
    for keys in [
        "ctrl-shift-c",
        "ctrl-shift-v",
        "ctrl-tab",
        "ctrl-shift-tab",
        "p",
        "alt-p",
        "cmd-p",
    ] {
        assert!(!shell_first(keys), "{keys}");
    }
}
