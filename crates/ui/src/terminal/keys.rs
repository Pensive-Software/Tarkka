//! The keys a terminal takes from the app, and the bytes it sends a program for each keystroke,
//! as xterm sends them.

use gpui::{App, Keystroke, actions};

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
}

/// Whether the shell gets `keystroke` before Tarkka's shortcuts, under Shell first: any Ctrl key
/// but Ctrl Shift with a character, and Ctrl Tab, which a shell can't tell from Tab. Those stay
/// with Tarkka.
pub(super) fn shell_first(keystroke: &Keystroke) -> bool {
    let modifiers = &keystroke.modifiers;
    modifiers.control
        && !modifiers.platform
        && !modifiers.function
        && keystroke.key != "tab"
        && !ctrl_shift_character(keystroke)
}

/// Ctrl Shift with a character, such as Ctrl Shift C, which never reaches the shell as plain Ctrl.
fn ctrl_shift_character(keystroke: &Keystroke) -> bool {
    let modifiers = &keystroke.modifiers;
    modifiers.control && modifiers.shift && keystroke.key.chars().count() == 1
}

/// What to send for `keystroke`, or None for one the app keeps, such as one with Cmd.
/// `application_cursor` is the mode a program such as vim asks for, where the arrows and Home and
/// End send different bytes.
pub(super) fn bytes(keystroke: &Keystroke, application_cursor: bool) -> Option<Vec<u8>> {
    let modifiers = &keystroke.modifiers;
    if modifiers.platform || modifiers.function || ctrl_shift_character(keystroke) {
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
mod tests;
