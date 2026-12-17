//! The keys a terminal takes from the app, and the bytes it sends a program for each keystroke,
//! as xterm sends them.

use gpui::{App, Keystroke, NoAction, actions};

use crate::key_binding;

actions!(terminal, [Paste]);

pub(super) const CONTEXT: &str = "Terminal";

pub(crate) fn bind_keys(cx: &mut App) {
    let context = Some(CONTEXT);
    if cfg!(target_os = "macos") {
        cx.bind_keys([key_binding("cmd-v", Paste, context, cx)]);
        return;
    }
    cx.bind_keys([key_binding("ctrl-shift-v", Paste, context, cx)]);
    // Elsewhere the app's shortcuts take Ctrl, and these are a shell's: tmux's prefix, killing
    // the rest of the line, running a command from history and cancelling a search.
    cx.bind_keys(
        ["ctrl-b", "ctrl-k", "ctrl-o", "ctrl-g"]
            .map(|keys| key_binding(keys, NoAction, context, cx)),
    );
}

/// What to send for `keystroke`, or None for one the app keeps, such as one with Cmd.
/// `application_cursor` is the mode a program such as vim asks for, where the arrows and Home and
/// End send different bytes.
pub(super) fn bytes(keystroke: &Keystroke, application_cursor: bool) -> Option<Vec<u8>> {
    let modifiers = &keystroke.modifiers;
    if modifiers.platform || modifiers.function {
        return None;
    }
    // xterm numbers a combination as 1 plus 1 for Shift, 2 for Alt and 4 for Ctrl.
    let combination = 1
        + u8::from(modifiers.shift)
        + 2 * u8::from(modifiers.alt)
        + 4 * u8::from(modifiers.control);
    let cursor = |end: char| {
        if combination > 1 {
            format!("\x1b[1;{combination}{end}")
        } else if application_cursor {
            format!("\x1bO{end}")
        } else {
            format!("\x1b[{end}")
        }
    };
    let function = |end: char| match combination {
        1 => format!("\x1bO{end}"),
        _ => format!("\x1b[1;{combination}{end}"),
    };
    let tilde = |number: u8| match combination {
        1 => format!("\x1b[{number}~"),
        _ => format!("\x1b[{number};{combination}~"),
    };
    let escaped = |bytes: &[u8]| {
        let mut escaped = if modifiers.alt {
            vec![0x1b]
        } else {
            Vec::new()
        };
        escaped.extend_from_slice(bytes);
        escaped
    };
    let named = match keystroke.key.as_str() {
        "up" => cursor('A'),
        "down" => cursor('B'),
        "right" => cursor('C'),
        "left" => cursor('D'),
        "home" => cursor('H'),
        "end" => cursor('F'),
        "f1" => function('P'),
        "f2" => function('Q'),
        "f3" => function('R'),
        "f4" => function('S'),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        "tab" if modifiers.shift => "\x1b[Z".into(),
        "tab" => return Some(escaped(b"\t")),
        "enter" => return Some(escaped(b"\r")),
        "escape" => return Some(escaped(b"\x1b")),
        "backspace" if modifiers.control => return Some(escaped(b"\x08")),
        "backspace" => return Some(escaped(b"\x7f")),
        "space" if modifiers.control => return Some(escaped(b"\0")),
        key if modifiers.control => return control(key).map(|byte| escaped(&[byte])),
        key => {
            let single = (key.chars().count() == 1).then_some(key);
            let typed = keystroke.key_char.as_deref().or(single)?;
            // Option on a Mac composes another character, which goes as it is.
            if modifiers.alt && typed != key {
                return Some(typed.as_bytes().to_vec());
            }
            return Some(escaped(typed.as_bytes()));
        }
    };
    Some(named.into_bytes())
}

/// The control character Ctrl and `key` make, such as 3 for Ctrl C.
fn control(key: &str) -> Option<u8> {
    let &[key] = key.as_bytes() else {
        return None;
    };
    match key {
        b'a'..=b'z' => Some(key - b'a' + 1),
        b'@' | b'2' => Some(0),
        b'[' | b'3' => Some(0x1b),
        b'\\' | b'4' => Some(0x1c),
        b']' | b'5' => Some(0x1d),
        b'^' | b'6' => Some(0x1e),
        b'_' | b'-' | b'7' => Some(0x1f),
        b'8' => Some(0x7f),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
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
    fn the_app_keeps_cmd() {
        assert_eq!(sent("cmd-v"), None);
    }
}
