//! How writing a file went, when it's only written if it's still as it was last read.

pub(crate) enum Save<OnDisk> {
    /// It holds this text now.
    Written(String),
    /// Something else changed it to this, so nothing was written.
    ChangedOnDisk(OnDisk),
}
