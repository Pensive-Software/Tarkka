//! The connection a screen gets its departures over.

use std::io::{self, BufRead, BufReader, Read};

use tracing::error;

/// Calls `show` with each line that comes in, until the connection drops.
pub fn follow<C: Read>(connect: impl Fn() -> io::Result<C>, mut show: impl FnMut(&str)) {
    let connection = match connect() {
        Ok(connection) => connection,
        Err(error) => return error!(%error, "couldn't connect"),
    };
    for line in BufReader::new(connection).lines() {
        match line {
            Ok(line) => show(&line),
            Err(error) => return error!(%error, "lost the connection"),
        }
    }
}
