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
