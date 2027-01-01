//! Draws SVG files, the format of most badges, each in a process of its own.
//!
//! Anyone who comments on a pull request can link one, and resvg, which draws them, doesn't stop a file of
//! 100 bytes from crashing it, filling the memory or never finishing. Nothing in the same process can stop
//! that, so Tarkka starts itself again for each, and that process ends itself at a limit.
//!
//! The process is a workaround. It can go, and [`drawing::draw`] be called directly, once GPUI's version of
//! resvg draws or refuses every file in `crates/tarkka/tests/draw_svg.rs` by itself. That takes:
//! - resvg 0.50, which refuses masks that refer to each other in a circle.
//! - <https://github.com/linebender/tiny-skia/pull/194>, for the crash on huge shapes.
//! - Limits on time and memory, such as <https://github.com/linebender/resvg/issues/815> asks for.
//!
//! Even then, `main` has to exit when it's given [`HELPER_FLAG`]. A Tarkka that was updated while it runs
//! starts the new one for each SVG, which would otherwise open its window.

mod drawing;
mod helper;
mod memory;

use std::{
    env,
    io::{Read as _, Write as _},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

use model::DrawnSvg;

pub use helper::run as run_helper;

/// The argument that has Tarkka run as the helper.
pub const HELPER_FLAG: &str = "--draw-svg";

/// How long to wait for the helper, which ends itself long before this. But a program that another thread
/// starts at the same moment can inherit the helper's pipes, and hold them open for as long as it runs.
const GIVE_UP: Duration = Duration::from_secs(10);

/// Draws the SVG in `file` with neither side longer than `longest`. Gives `None` when resvg can't, or it
/// takes too much. Blocks for as long as that takes.
pub fn draw(file: &[u8], longest: u32) -> Option<DrawnSvg> {
    draw_with(&env::current_exe().ok()?, file, longest)
}

/// [`draw`], with the executable at `tarkka` as the helper.
pub fn draw_with(tarkka: &Path, file: &[u8], longest: u32) -> Option<DrawnSvg> {
    let mut command = Command::new(tarkka);
    command.args([HELPER_FLAG, &longest.to_string()]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    decode(&output_of(command, file, GIVE_UP)?)
}

/// What `command` prints when it's given `input`, or `None` if its output is still open after `limit`.
fn output_of(mut command: Command, input: &[u8], limit: Duration) -> Option<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let input = input.to_vec();
    let (done, waiting) = mpsc::channel();
    // A thread of its own, as nothing can interrupt it while another program holds a pipe.
    let exchange = move || {
        let (mut stdin, mut stdout) = pipes?;
        // When this fails the child has ended, and its output says how far it got.
        stdin.write_all(&input).ok();
        drop(stdin);
        let mut output = Vec::new();
        stdout.read_to_end(&mut output).ok()?;
        done.send(output).ok()
    };
    thread::Builder::new().spawn(exchange).ok();
    let output = waiting.recv_timeout(limit).ok();
    child.kill().ok();
    child.wait().ok();
    output
}

fn encode(drawn: &DrawnSvg) -> Vec<u8> {
    let (columns, rows) = drawn.resolution;
    let numbers = [columns, rows, drawn.width, drawn.height];
    let mut bytes = numbers.map(u32::to_le_bytes).concat();
    bytes.extend_from_slice(&drawn.pixels);
    bytes
}

/// Gives `None` for the output of a helper that ended before it was done.
fn decode(bytes: &[u8]) -> Option<DrawnSvg> {
    let (numbers, pixels) = bytes.split_first_chunk::<16>()?;
    let (numbers, _) = numbers.as_chunks::<4>();
    let [columns, rows, width, height] = [0, 1, 2, 3].map(|at| u32::from_le_bytes(numbers[at]));
    (pixels.len() == columns as usize * rows as usize * 4).then(|| DrawnSvg {
        pixels: pixels.to_vec(),
        resolution: (columns, rows),
        width,
        height,
    })
}

#[cfg(all(test, unix))]
mod tests;
