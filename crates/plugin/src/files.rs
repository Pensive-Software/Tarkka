//! A plugin's calls for many files at once, [`host::ListFiles`] and [`host::ReadFiles`],
//! answered in its host rather than by Tarkka, so the files' bytes cross no pipe.
//!
//! Each file read through WASI is several calls into the host, each checked and copied, which
//! costs about five times a native read. These read natively, in parallel, from the folders WASI
//! lends the plugin, and keep to them as WASI does: a path can't climb out with `..`, and a link
//! is followed only to somewhere in the same folder. The host's own sandbox is a second wall
//! behind that.
//!
//! It needs nothing of Tarkka's but the protocol, so a benchmark can build it on its own.

use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read as _},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    thread,
};

use plugin_protocol::{FileError, host};

/// Each reader thread takes at least this many files, so a small batch is read on the calling
/// thread.
const FILES_PER_READER: usize = 16;
/// The most threads one batch is read on.
const MAX_READERS: usize = 16;

/// The folders a plugin is lent, as WASI lends them.
pub(crate) struct Folders {
    folders: Vec<Folder>,
}

/// A folder a plugin is lent.
struct Folder {
    /// Where the plugin sees it, such as `/workspace`.
    guest: String,
    /// Where it is, as Tarkka lent it, which its files are opened through.
    host: PathBuf,
    /// Where it really is, as [`open_real`] says, which only that compares with.
    real: PathBuf,
}

impl Folders {
    /// `folders`, each as the plugin sees it and where it is. One that isn't there is left out.
    pub(crate) fn new(folders: impl IntoIterator<Item = (String, PathBuf)>) -> Self {
        let folders = folders
            .into_iter()
            .filter_map(|(guest, host)| {
                let guest = guest.trim_end_matches('/').to_owned();
                let (_, real) = open_real(&host).ok()?;
                Some(Folder { guest, host, real })
            })
            .collect();
        Self { folders }
    }

    /// Answers [`host::ListFiles`].
    pub(crate) fn list_files(&self, call: host::ListFiles) -> Result<Vec<String>, FileError> {
        let (root, parts) = self.resolve(&call.folder)?;
        let mut folder = root.host.clone();
        folder.extend(&parts);
        let (opened, real) = open_real(&folder).map_err(file_error)?;
        if !real.starts_with(&root.real) {
            return Err(FileError::Refused);
        }
        if !opened.metadata().is_ok_and(|metadata| metadata.is_dir()) {
            return Err(FileError::Failed("it isn't a folder".into()));
        }
        let mut files = Vec::new();
        let walk = Walk {
            root: &root.real,
            skip: &call.skip,
        };
        walk.folder(&folder, "", &mut files).map_err(file_error)?;
        files.sort_unstable();
        Ok(files)
    }

    /// Answers [`host::ReadFiles`], on several threads when there are many.
    pub(crate) fn read_files(&self, call: host::ReadFiles) -> Vec<Result<Vec<u8>, FileError>> {
        let paths = call.paths;
        let cores = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        let readers = (paths.len() / FILES_PER_READER).clamp(1, cores.min(MAX_READERS));
        if readers == 1 {
            return self.read_all(&paths);
        }
        // Neighbouring paths are often in the same folder, which each reader checks once.
        let chunk = paths.len().div_ceil(readers);
        thread::scope(|scope| {
            let readers: Vec<_> = paths
                .chunks(chunk)
                .map(|chunk| (chunk.len(), scope.spawn(|| self.read_all(chunk))))
                .collect();
            readers
                .into_iter()
                .flat_map(|(len, reader)| {
                    reader.join().unwrap_or_else(|_| {
                        vec![Err(FileError::Failed("reading it failed".into())); len]
                    })
                })
                .collect()
        })
    }

    fn read_all(&self, paths: &[String]) -> Vec<Result<Vec<u8>, FileError>> {
        let mut checked = HashMap::new();
        paths
            .iter()
            .map(|path| self.read(path, &mut checked))
            .collect()
    }

    /// The bytes of the file at `path`. `checked` remembers which folders were found inside the
    /// one they're in, or why not.
    fn read(
        &self,
        path: &str,
        checked: &mut HashMap<PathBuf, Result<(), FileError>>,
    ) -> Result<Vec<u8>, FileError> {
        let (root, parts) = self.resolve(path)?;
        let Some((name, folders)) = parts.split_last() else {
            return Err(FileError::Failed("it's a folder".into()));
        };
        let mut folder = root.host.clone();
        folder.extend(folders);
        // A folder on the way could be a link out.
        if !folders.is_empty() {
            checked
                .entry(folder.clone())
                .or_insert_with(|| match open_real(&folder) {
                    Ok((_, real)) if real.starts_with(&root.real) => Ok(()),
                    Ok(_) => Err(FileError::Refused),
                    Err(error) => Err(file_error(error)),
                })
                .clone()?;
        }
        let file = folder.join(name);
        match open_unless_link(&file) {
            Ok(Some(opened)) => read_open(opened),
            // A link is followed only to somewhere in the same folder.
            Ok(None) => match open_real(&file) {
                Ok((opened, real)) if real.starts_with(&root.real) => read_open(opened),
                Ok(_) => Err(FileError::Refused),
                Err(error) => Err(file_error(error)),
            },
            Err(error) => Err(file_error(error)),
        }
    }

    /// The real folder `path` is in, and the parts of its path from there, none of which leads
    /// out of it.
    fn resolve<'a>(&self, path: &'a str) -> Result<(&Folder, Vec<&'a str>), FileError> {
        let (root, rest) = self
            .folders
            .iter()
            .find_map(|folder| {
                let rest = path.strip_prefix(folder.guest.as_str())?;
                (rest.is_empty() || rest.starts_with('/')).then_some((folder, rest))
            })
            .ok_or(FileError::Refused)?;
        let parts: Vec<_> = rest.split('/').filter(|part| !part.is_empty()).collect();
        if parts.iter().any(|part| !plain_name(part)) {
            return Err(FileError::Refused);
        }
        Ok((root, parts))
    }
}

/// A walk through a folder for [`host::ListFiles`].
struct Walk<'a> {
    /// Where the folder listed really is, as [`open_real`] says.
    root: &'a Path,
    skip: &'a [String],
}

impl Walk<'_> {
    /// Adds every file in `folder`, which the plugin sees at `prefix`, to `files`.
    fn folder(&self, folder: &Path, prefix: &str, files: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            // A name that isn't Unicode has no path in the protocol.
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if !self.skip.contains(&name) {
                    // A folder it can't read is left out, as the rest still helps.
                    self.folder(&entry.path(), &path, files).ok();
                }
            } else if kind.is_file() {
                files.push(path);
            } else if kind.is_symlink() && self.leads_to_file_inside(&entry.path()) {
                // Links to folders aren't followed, which also keeps a loop of them from
                // walking forever.
                files.push(path);
            }
        }
        Ok(())
    }

    fn leads_to_file_inside(&self, link: &Path) -> bool {
        open_real(link).is_ok_and(|(opened, real)| {
            real.starts_with(self.root)
                && opened.metadata().is_ok_and(|metadata| metadata.is_file())
        })
    }
}

/// Whether `part` names something in a folder, rather than leading elsewhere, as `..` or a drive
/// does.
fn plain_name(part: &str) -> bool {
    if matches!(part, "." | "..") || part.contains(['\\', '\0']) {
        return false;
    }
    if cfg!(windows) {
        // Windows reads a name ending in a dot or space as the name without it, and `:` names a
        // file's other streams or a drive.
        return !part.contains(':') && !part.ends_with(['.', ' ']) && !is_device(part);
    }
    true
}

/// Whether Windows reads `name` as a device, such as `NUL` or `com1.txt`, in any folder.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|device| {
        stem.strip_prefix(device).is_some_and(|number| {
            matches!(
                number,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"
            ) || matches!(number, "¹" | "²" | "³")
        })
    })
}

/// What's at `path`, a file or a folder, opened with every link followed, and where it really is,
/// in a form only compared with others this gives.
///
/// On Windows that's the path on its volume's device, such as `\Device\HarddiskVolume3\Users`.
/// A sandbox started by a Tarkka running as administrator isn't told which drive a volume is, so
/// a path with a drive letter, which `fs::canonicalize` gives, is refused there.
fn open_real(path: &Path) -> io::Result<(File, PathBuf)> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;

        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

        // Backup semantics let a folder be opened too.
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        let real = device_path(&file)?;
        Ok((file, real))
    }
    #[cfg(not(windows))]
    {
        let real = fs::canonicalize(path)?;
        Ok((File::open(&real)?, real))
    }
}

/// Where `file` is on its volume's device, with every link followed.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "GetFinalPathNameByHandleW, which std calls only for a path with a drive letter"
)]
fn device_path(file: &File) -> io::Result<PathBuf> {
    use std::os::windows::{ffi::OsStringExt as _, io::AsRawHandle as _};

    use windows_sys::Win32::Storage::FileSystem::{
        FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW, VOLUME_NAME_NT,
    };

    let mut buffer = vec![0_u16; 512];
    loop {
        let len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        // SAFETY: the handle is open, and the buffer is as long as it's told.
        let written = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                len,
                FILE_NAME_NORMALIZED | VOLUME_NAME_NT,
            )
        } as usize;
        if written == 0 {
            return Err(io::Error::last_os_error());
        }
        // Too short, so it said how long it needs to be, with the nul.
        if written >= buffer.len() {
            buffer.resize(written, 0);
            continue;
        }
        buffer.truncate(written);
        return Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer)));
    }
}

/// The file at `path`, opened without following a link, or `None` when it's a link.
fn open_unless_link(path: &Path) -> io::Result<Option<File>> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};

        /// Opens a link itself rather than what it leads to.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let metadata = file.metadata()?;
        if metadata.file_type().is_symlink() {
            return Ok(None);
        }
        // Another kind of reparse point, such as a file kept in the cloud, reads as itself only
        // when opened the usual way.
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return File::open(path).map(Some);
        }
        Ok(Some(file))
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
        {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.raw_os_error() == Some(libc::ELOOP) => Ok(None),
            Err(error) => Err(error),
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = path;
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn read_open(mut file: File) -> Result<Vec<u8>, FileError> {
    let size = file.metadata().map_or(0, |metadata| metadata.len());
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    file.read_to_end(&mut bytes).map_err(file_error)?;
    Ok(bytes)
}

fn file_error(error: io::Error) -> FileError {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => FileError::NotFound,
        _ => FileError::Failed(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
