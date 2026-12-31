//! The connection a screen gets its departures over.

use std::{
    io::{self, BufRead, BufReader, Read},
    thread,
    time::Duration,
};

use tracing::warn;

const RECONNECT_AFTER: Duration = Duration::from_secs(5);

/// Calls `show` with each line that comes in, and connects again whenever the connection drops.
pub fn follow<C: Read>(connect: impl Fn() -> io::Result<C>, mut show: impl FnMut(&str)) -> ! {
    loop {
        if let Err(error) = read(&connect, &mut show) {
            warn!(%error, "lost the connection");
        }
        thread::sleep(RECONNECT_AFTER);
    }
}

fn read<C: Read>(
    connect: impl Fn() -> io::Result<C>,
    mut show: impl FnMut(&str),
) -> io::Result<()> {
    for line in BufReader::new(connect()?).lines() {
        show(&line?);
    }
    Ok(())
}
