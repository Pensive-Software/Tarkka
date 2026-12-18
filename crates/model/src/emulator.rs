//! The terminal emulator: it keeps the screen a program draws with the bytes it prints, and
//! answers the questions a program asks its terminal.

use std::num::NonZeroU16;

use gpui::SharedString;

use crate::GridSize;

/// How many lines that scroll off the top are kept for scrolling back.
const SCROLLBACK: usize = 10_000;

pub struct Emulator {
    parser: vt100::Parser<Callbacks>,
}

impl Emulator {
    pub fn new(size: GridSize) -> Self {
        let (rows, cols) = cells(size);
        let parser =
            vt100::Parser::new_with_callbacks(rows, cols, SCROLLBACK, Callbacks::default());
        Self { parser }
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    /// The title the program set, as a terminal app shows in its tab.
    pub fn title(&self) -> Option<&SharedString> {
        self.parser.callbacks().title.as_ref()
    }

    /// Shows what the program printed, and returns the terminal's answers to the questions in it,
    /// for the caller to send back as if they were typed.
    pub fn process(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.parser.process(bytes);
        std::mem::take(&mut self.parser.callbacks_mut().answers)
    }

    /// How many lines back from the newest output the screen shows.
    pub fn scrolled_back(&self) -> usize {
        self.parser.screen().scrollback()
    }

    /// Shows the screen `lines` back from the newest output, as far back as it keeps.
    pub fn scroll_back(&mut self, lines: usize) {
        self.parser.screen_mut().set_scrollback(lines);
    }

    pub fn resize(&mut self, size: GridSize) {
        let (rows, cols) = cells(size);
        self.parser.set_size(rows, cols);
    }
}

#[derive(Default)]
struct Callbacks {
    title: Option<SharedString>,
    answers: Vec<u8>,
}

impl vt100::Callbacks for Callbacks {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        let title = String::from_utf8_lossy(title).trim().to_owned();
        self.title = (!title.is_empty()).then(|| title.into());
    }

    /// Windows' pseudo-console asks where the cursor is before it starts the program, and waits
    /// for the answer.
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        intermediate: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        action: char,
    ) {
        let answer = match (intermediate, params, action) {
            // Where the cursor is, counted from 1.
            (None, [[6]], 'n') => {
                let (row, col) = screen.cursor_position();
                format!("\x1b[{};{}R", row + 1, col + 1)
            }
            // Whether the terminal is working.
            (None, [[5]], 'n') => "\x1b[0n".into(),
            // What kind of terminal it is: a VT100 with advanced video.
            (None, [] | [[0]], 'c') => "\x1b[?1;2c".into(),
            _ => return,
        };
        self.answers.extend_from_slice(answer.as_bytes());
    }
}

/// The emulator needs at least one row and column, which a collapsed view could ask for.
fn cells(size: GridSize) -> (NonZeroU16, NonZeroU16) {
    let at_least_one = |count: u16| NonZeroU16::new(count).unwrap_or(NonZeroU16::MIN);
    (at_least_one(size.rows), at_least_one(size.cols))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: GridSize = GridSize { rows: 10, cols: 40 };

    #[test]
    fn the_terminal_answers_where_its_cursor_is() {
        let mut emulator = Emulator::new(SIZE);
        assert_eq!(emulator.process(b"ab\r\ncd\x1b[6n"), b"\x1b[2;3R");
        assert_eq!(emulator.screen().contents(), "ab\ncd");
    }

    #[test]
    fn the_terminal_answers_its_status_and_kind() {
        let mut emulator = Emulator::new(SIZE);
        assert_eq!(emulator.process(b"\x1b[5n"), b"\x1b[0n");
        assert_eq!(emulator.process(b"\x1b[c"), b"\x1b[?1;2c");
        assert_eq!(emulator.process(b"plain text"), b"");
    }

    #[test]
    fn a_title_the_program_sets_is_kept() {
        let mut emulator = Emulator::new(SIZE);
        emulator.process(b"\x1b]2;cargo test\x07");
        assert_eq!(
            emulator.title().map(SharedString::as_ref),
            Some("cargo test")
        );
    }
}
