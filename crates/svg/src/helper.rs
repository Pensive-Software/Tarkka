//! The process that draws one SVG, and ends itself once that takes too long or too much memory.

#![expect(
    unsafe_code,
    reason = "only libc can end a process at once, and have that happen when its stack overflows"
)]

use std::{
    env,
    io::{self, Read as _, Write as _},
    panic,
    sync::mpsc,
    thread,
    time::Duration,
};

use crate::{drawing, encode, memory};

/// A badge takes a few milliseconds, and the largest charts about 300.
const MOST_TIME: Duration = Duration::from_secs(1);
/// What a file can take on top of itself and the fonts. Large charts take about 20 MB.
const MOST_MEMORY: isize = 128 * 1024 * 1024;
/// The same on every system. Windows gives a main thread only 1 MB, which a real file could need more than.
const STACK: usize = 8 * 1024 * 1024;

/// Reads an SVG from standard input and writes it drawn to standard output, or nothing if it can't.
pub fn run() -> ! {
    end_without_a_crash_report();
    let longest = env::args().nth(2).and_then(|it| it.parse().ok());
    let mut file = Vec::new();
    let (Some(longest), Ok(_)) = (longest, io::stdin().read_to_end(&mut file)) else {
        end();
    };
    let fonts = drawing::fonts();
    // Only from here on, so a slow start or a lot of fonts doesn't count against the file.
    memory::limit(MOST_MEMORY);
    let (done, waiting) = mpsc::channel();
    let drawing = move || {
        if let Some(drawn) = drawing::draw(&file, longest, fonts) {
            let mut output = io::stdout().lock();
            output.write_all(&encode(&drawn)).ok();
            output.flush().ok();
        }
        done.send(()).ok();
    };
    let drawing = thread::Builder::new().stack_size(STACK).spawn(drawing);
    if drawing.is_ok() {
        waiting.recv_timeout(MOST_TIME).ok();
    }
    end();
}

/// Has a crash end the process quietly, as the system would otherwise report it as one of Tarkka.
fn end_without_a_crash_report() {
    // At the first panic, since a second one while the first unwinds is a crash.
    panic::set_hook(Box::new(|_| end()));
    #[cfg(unix)]
    {
        extern "C" fn on_abort(_: libc::c_int) {
            end();
        }
        let on_abort: extern "C" fn(libc::c_int) = on_abort;
        // SAFETY: the handler only calls `_exit`, which a signal handler may. Rust aborts when a stack
        // overflows.
        unsafe { libc::signal(libc::SIGABRT, on_abort as libc::sighandler_t) };
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{SEM_NOGPFAULTERRORBOX, SetErrorMode};
        // SAFETY: a plain call.
        unsafe { SetErrorMode(SEM_NOGPFAULTERRORBOX) };
    }
}

/// Ends the process at once, whatever its other threads are doing.
pub(crate) fn end() -> ! {
    // SAFETY: a plain call, which runs none of the process's own code.
    unsafe { libc::_exit(0) }
}
