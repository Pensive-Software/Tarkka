//! An AppContainer, with a capability for each folder it may use, in a job.
//!
//! A process in an AppContainer can open only what grants its container, or a capability it
//! holds, or every app package. Tarkka grants each folder to a capability named from its path,
//! so every sandbox given that folder shares one grant, and the folder is walked once. It has no
//! network capability, so it reaches no network, the machine's own included.

#![expect(
    unsafe_code,
    reason = "AppContainers, job objects and process attributes are Win32 calls"
)]

use std::{
    ffi::{OsStr, OsString, c_void},
    fs, io,
    mem::{MaybeUninit, size_of, zeroed},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt as _,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::ExitStatus,
    ptr::{null, null_mut},
    sync::{
        Mutex,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

use anyhow::{Context as _, Result, bail};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, HANDLE,
        HANDLE_FLAG_INHERIT, HLOCAL, INVALID_HANDLE_VALUE, LocalFree, SetHandleInformation,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_REVISION, ACL_SIZE_INFORMATION,
        AclSizeInformation,
        Authorization::{
            EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, NO_MULTIPLE_TRUSTEE,
            SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW, SetSecurityInfo,
            TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
        },
        CopySid, DACL_SECURITY_INFORMATION, DeriveCapabilitySidsFromName, EqualSid, FreeSid,
        GetAce, GetAclInformation, GetLengthSid, INHERITED_ACE, InitializeAcl,
        Isolation::{CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName},
        NO_INHERITANCE, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES,
        SID_AND_ATTRIBUTES, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        UNPROTECTED_DACL_SECURITY_INFORMATION,
    },
    Storage::FileSystem::{
        CreateFileW, DELETE, FILE_DELETE_CHILD, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, READ_CONTROL,
        WRITE_DAC,
    },
    System::{
        Console::{GetStdHandle, STD_ERROR_HANDLE},
        IO::DeviceIoControl,
        Ioctl::FSCTL_SET_REPARSE_POINT,
        JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_DESKTOP,
            JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
            JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES,
            JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
            JOB_OBJECT_UILIMIT_WRITECLIPBOARD, JOBOBJECT_BASIC_UI_RESTRICTIONS,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicUIRestrictions,
            JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
        },
        Threading::{
            CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
            DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess,
            INFINITE, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
            STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
        },
    },
};

use crate::{Command, Policy, Report, Stderr, path_key};

/// What a capability lets its holder do to a folder.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
}

impl Access {
    fn mask(self) -> u32 {
        match self {
            Self::Read => FILE_GENERIC_READ | FILE_GENERIC_EXECUTE,
            // Not WRITE_DAC or WRITE_OWNER, so it can't hand what it may change to anyone else.
            Self::Write => {
                FILE_GENERIC_READ
                    | FILE_GENERIC_WRITE
                    | FILE_GENERIC_EXECUTE
                    | DELETE
                    | FILE_DELETE_CHILD
            }
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

/// A security identifier, copied into memory of its own.
struct Sid(Vec<u8>);

impl Sid {
    /// Copies `sid`, which stays the caller's to free.
    fn copy(sid: PSID) -> Result<Self> {
        // SAFETY: `sid` is a valid SID, and the buffer is as long as it says it needs.
        unsafe {
            let len = GetLengthSid(sid);
            let mut bytes = vec![0u8; len as usize];
            if CopySid(len, bytes.as_mut_ptr().cast(), sid) == 0 {
                return Err(io::Error::last_os_error().into());
            }
            Ok(Self(bytes))
        }
    }

    fn as_psid(&self) -> PSID {
        self.0.as_ptr().cast_mut().cast()
    }
}

/// ALL APPLICATION PACKAGES, S-1-15-2-1, which every AppContainer's process belongs to.
fn all_packages() -> Sid {
    // Revision 1, two sub-authorities, authority 15, then 2 and 1, little-endian.
    Sid(vec![1, 2, 0, 0, 0, 0, 0, 15, 2, 0, 0, 0, 1, 0, 0, 0])
}

/// Held while a container is made, since a process started in one that another thread is still
/// making fails as if its program weren't there.
static MAKING: Mutex<()> = Mutex::new(());

/// The AppContainer called `name`, made the first time it's asked for.
fn container(name: &str) -> Result<Sid> {
    let _making = MAKING.lock().unwrap_or_else(|error| error.into_inner());
    make_container(&format!("Tarkka.{}", container_name(name)))
}

fn make_container(name: &str) -> Result<Sid> {
    let name = wide(name);
    let mut sid: PSID = null_mut();
    // SAFETY: the strings end in nul, and a SID it returns is freed with FreeSid.
    unsafe {
        let made = CreateAppContainerProfile(
            name.as_ptr(),
            name.as_ptr(),
            name.as_ptr(),
            null(),
            0,
            &mut sid,
        );
        // It's there already, from an earlier start.
        if made < 0 {
            let derived = DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid);
            if derived < 0 {
                bail!("Windows didn't make an AppContainer for it: {made:#x}");
            }
        }
        let copy = Sid::copy(sid);
        FreeSid(sid);
        copy
    }
}

/// `name` as an AppContainer allows: at most 64 characters of letters, digits, `.` and `-`.
fn container_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '.'
            }
        })
        .collect();
    if clean.len() <= 40 {
        clean
    } else {
        format!("{}.{}", &clean[..23], path_key(Path::new(name)))
    }
}

/// The capability that lets its holder use `path` as `access` says.
fn capability(path: &Path, access: Access) -> Result<(String, Sid)> {
    let name = format!("tarkka-{}-{}", access.word(), path_key(path));
    Ok((name.clone(), derive_capability(&name)?))
}

/// The capability called `name`, which is Windows' own for a name it knows, such as
/// `internetClient`.
fn derive_capability(name: &str) -> Result<Sid> {
    let wide_name = wide(name);
    let (mut groups, mut sids) = (MaybeUninit::<*mut PSID>::uninit(), MaybeUninit::uninit());
    let (mut group_count, mut count) = (0, 0);
    // SAFETY: the name ends in nul, the arrays are read only once it says it wrote them, and
    // every SID and array it returns is freed with LocalFree.
    unsafe {
        if DeriveCapabilitySidsFromName(
            wide_name.as_ptr(),
            groups.as_mut_ptr(),
            &mut group_count,
            sids.as_mut_ptr(),
            &mut count,
        ) == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        let (groups, sids) = (groups.assume_init(), sids.assume_init());
        let copy = if count == 0 || sids.is_null() {
            Err(anyhow::anyhow!("Windows made no capability called {name}"))
        } else {
            Sid::copy(*sids)
        };
        for (array, len) in [(groups, group_count), (sids, count)] {
            if array.is_null() {
                continue;
            }
            for index in 0..len as usize {
                LocalFree(*array.add(index) as HLOCAL);
            }
            LocalFree(array as HLOCAL);
        }
        copy
    }
}

/// Only one sandbox's grants are written at a time, so two servers starting in one worktree don't
/// both walk it.
static GRANTING: Mutex<()> = Mutex::new(());

/// How many of a folder's files are checked to see how far its grant has got.
const SAMPLE: usize = 256;

/// How often they're checked.
const SAMPLED_EVERY: Duration = Duration::from_millis(250);

/// Lets the holder of a capability use each file and folder `policy` names as it says, and returns
/// the capabilities.
///
/// The permission is written onto every file under a folder, which takes about a tenth of a
/// millisecond a file, so it's done only when it isn't there already, and `report` is told how
/// far it's got. The policy's `state` records each grant that finished, so one cut short, as when
/// Tarkka was closed while it ran, is done again.
///
/// Also returns what it couldn't let the sandbox read, as only an administrator may change who
/// reads it. That's checked again at each start, cheaply, before anything is counted.
fn grant_all(policy: &Policy, report: Report<'_>) -> Result<(Vec<Sid>, Vec<PathBuf>)> {
    let _granting = GRANTING.lock().unwrap_or_else(|error| error.into_inner());
    let wanted = (policy.read.iter().map(|path| (path, Access::Read)))
        .chain(policy.write.iter().map(|path| (path, Access::Write)));
    let (mut sids, mut pending, mut unreadable) = (Vec::new(), Vec::new(), Vec::new());
    for (path, access) in wanted {
        let (name, sid) = capability(path, access)?;
        let done = (policy.state.as_ref()).map(|state| state.join("grants").join(&name));
        let finished = done.as_ref().is_none_or(|done| done.exists());
        // Such as a JDK in Program Files, which only an administrator could grant anything in.
        let readable_already =
            access == Access::Read && allows(path, &all_packages(), access.mask(), true)?;
        let granted = readable_already || (finished && allows(path, &sid, access.mask(), false)?);
        if !granted {
            // Such as a JDK an installer unpacked elsewhere, which app packages can't read.
            if access == Access::Read && !may_grant(path) {
                unreadable.push(path.clone());
            } else {
                pending.push((path, access, sids.len(), done));
            }
        }
        sids.push(sid);
    }
    if pending.is_empty() {
        return Ok((sids, unreadable));
    }
    report(None);
    let counted: Vec<_> = pending
        .iter()
        .map(|(path, ..)| Files::count(path))
        .collect();
    let total = counted.iter().map(|files| files.count).sum::<u64>() as f32;
    let mut before = 0;
    for ((path, access, sid, done), files) in pending.into_iter().zip(&counted) {
        let sid = &sids[sid];
        let (stop, stopped) = mpsc::channel::<()>();
        let granted = thread::scope(|scope| {
            scope.spawn(move || {
                let mut granted = 0.0_f32;
                while stopped.recv_timeout(SAMPLED_EVERY) == Err(RecvTimeoutError::Timeout) {
                    granted = granted.max(files.granted(sid, access.mask()));
                    report(Some((before as f32 + granted * files.count as f32) / total));
                }
            });
            let written = grant(path, access, sid, done.as_deref());
            drop(stop);
            written
        })?;
        if !granted {
            unreadable.push(path.clone());
        }
        before += files.count;
    }
    Ok((sids, unreadable))
}

/// Whether Tarkka may change who may open `path`, which only its owner or an administrator may.
fn may_grant(path: &Path) -> bool {
    let path_wide = wide(path);
    // SAFETY: the path ends in nul, and the handle is closed as it's dropped.
    unsafe {
        let handle = CreateFileW(
            path_wide.as_ptr(),
            WRITE_DAC,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null::<SECURITY_ATTRIBUTES>(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            // Anything else, such as its being gone, is for the grant to say.
            return io::Error::last_os_error().raw_os_error() != Some(ERROR_ACCESS_DENIED as i32);
        }
        drop(OwnedHandle::from_raw_handle(handle as RawHandle));
    }
    true
}

/// Lets the holder of `sid` use `path` as `access` says, and records in `done` that it did. Says
/// whether it could, which it can't for a file or folder only an administrator may let others
/// read.
fn grant(path: &Path, access: Access, sid: &Sid, done: Option<&Path>) -> Result<bool> {
    let folder = path.is_dir();
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: access.mask(),
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: if folder {
            SUB_CONTAINERS_AND_OBJECTS_INHERIT
        } else {
            NO_INHERITANCE
        },
        Trustee: TRUSTEE_W {
            pMultipleTrustee: null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
            ptstrName: sid.as_psid().cast(),
        },
    };
    let path_wide = wide(path);
    // SAFETY: the path ends in nul, and what the calls allocate is freed with LocalFree.
    let error = unsafe {
        let (mut old, mut descriptor): (*mut ACL, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
        let error = GetNamedSecurityInfoW(
            path_wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut old,
            null_mut(),
            &mut descriptor,
        );
        if error != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(error as i32))
                .with_context(|| format!("Couldn't read who may open {}", path.display()));
        }
        // No list at all lets anyone open it, but not a sandbox, which only an entry naming it
        // lets in. A list made from none would hold only the sandbox's entry, and shut out
        // everyone else, its owner too, so it's left as it is: not lent to read, as a folder only
        // an administrator may change isn't, and refused to write to.
        if old.is_null() {
            LocalFree(descriptor as HLOCAL);
            if access == Access::Read {
                return Ok(false);
            }
            bail!(
                "{} has no list of who may open it, so a sandbox can't write to it, and giving it \
                 one would shut everyone else out. `icacls \"{}\" /reset` gives it the list of \
                 the folder it's in.",
                path.display(),
                path.display()
            );
        }
        let mut new: *mut ACL = null_mut();
        let mut error = SetEntriesInAclW(1, &entry, old, &mut new);
        if error == ERROR_SUCCESS {
            error = SetNamedSecurityInfoW(
                path_wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                new,
                null(),
            );
            LocalFree(new as HLOCAL);
        }
        LocalFree(descriptor as HLOCAL);
        error
    };
    // A folder only an administrator may change, as a JDK an installer unpacked can be.
    let granted = !(error == ERROR_ACCESS_DENIED && access == Access::Read);
    if granted && error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(error as i32))
            .with_context(|| format!("Couldn't let the sandbox use {}", path.display()));
    }
    if let Some(done) = done.filter(|_| granted) {
        let recorded = done
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(done, path.as_os_str().as_encoded_bytes()));
        recorded.with_context(|| format!("Couldn't record that {} is granted", path.display()))?;
    }
    Ok(granted)
}

/// Whether Tarkka's own token is elevated, as when it runs as administrator.
pub(crate) fn elevated() -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };

    // SAFETY: the token is this process's own, closed once it's read, and the answer is as long
    // as it's told.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0;
        let read = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        read != 0 && elevation.TokenIsElevated != 0
    }
}

/// Moves the file at `staged` to `at`, then gives it the entries `at`'s folder passes on and no
/// others, as a file made there would have. A moved file otherwise keeps those of the folder it
/// was written in, which a sandbox lent `at`'s folder may not be able to open.
pub(crate) fn place_file(staged: &Path, at: &Path) -> Result<()> {
    // Opened before it's moved, so the entries go to the file moved even if a sandbox puts
    // something else at `at` meanwhile.
    let file = fs::OpenOptions::new()
        .access_mode(READ_CONTROL | WRITE_DAC)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(staged)
        .with_context(|| format!("Couldn't open {}", staged.display()))?;
    fs::rename(staged, at).with_context(|| format!("Couldn't write {}", at.display()))?;
    // An empty list, aligned as the call needs, unprotected, so the folder's entries fill it.
    let mut list = [0_u32; size_of::<ACL>().div_ceil(size_of::<u32>())];
    let list = list.as_mut_ptr().cast::<ACL>();
    // SAFETY: the list is as large as an empty one, and aligned for it, and the handle is open.
    let error = unsafe {
        if InitializeAcl(list, size_of::<ACL>() as u32, ACL_REVISION) == 0 {
            return Err(io::Error::last_os_error())
                .with_context(|| format!("Couldn't let the sandbox use {}", at.display()));
        }
        SetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            list,
            null(),
        )
    };
    if error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(error as i32))
            .with_context(|| format!("Couldn't let the sandbox use {}", at.display()));
    }
    Ok(())
}

/// What a grant writes to: a file, or a folder and everything in it, not following links.
struct Files {
    count: u64,
    /// Some of them, each as likely as another, to check how far the grant has got.
    sample: Vec<PathBuf>,
}

impl Files {
    fn count(path: &Path) -> Self {
        let mut files = Self {
            count: 1,
            sample: vec![path.to_path_buf()],
        };
        let mut random = 0x2545_f491_4f6c_dd1d_u64;
        let mut folders = vec![path.to_path_buf()];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                // A junction or link, which a grant doesn't follow.
                if kind.is_symlink() {
                    continue;
                }
                if kind.is_dir() {
                    folders.push(entry.path());
                }
                files.count += 1;
                // Keeps each with the same chance, whatever the count comes to.
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                if files.sample.len() < SAMPLE {
                    files.sample.push(entry.path());
                } else if let Ok(slot) = usize::try_from(random % files.count)
                    && slot < SAMPLE
                {
                    files.sample[slot] = entry.path();
                }
            }
        }
        files
    }

    /// The fraction of the sample that lets `sid` do what `mask` says.
    fn granted(&self, sid: &Sid, mask: u32) -> f32 {
        let granted = (self.sample.iter())
            .filter(|path| allows(path, sid, mask, true).unwrap_or(false))
            .count();
        granted as f32 / self.sample.len() as f32
    }
}

/// Whether every app package may read `path`, and so every sandbox.
pub(crate) fn reads_anyway(path: &Path) -> bool {
    // What a link leads to has its own list of who may open it.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    allows(&path, &all_packages(), FILE_GENERIC_READ, true).unwrap_or(false)
}

/// Whether `path` itself lets `sid` do what `mask` says, counting what it inherits only when
/// `inherited`.
fn allows(path: &Path, sid: &Sid, mask: u32, inherited: bool) -> Result<bool> {
    let path_wide = wide(path);
    // SAFETY: the path ends in nul, the ACL it returns lives in `descriptor` until it's freed,
    // and each ACE is read as the header its type says.
    unsafe {
        let (mut dacl, mut descriptor): (*mut ACL, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
        let error = GetNamedSecurityInfoW(
            path_wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        );
        if error != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(error as i32))
                .with_context(|| format!("Couldn't read who may open {}", path.display()));
        }
        let mut found = false;
        let mut info: ACL_SIZE_INFORMATION = zeroed();
        if !dacl.is_null()
            && GetAclInformation(
                dacl,
                (&raw mut info).cast(),
                size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            ) != 0
        {
            for index in 0..info.AceCount {
                let mut ace = MaybeUninit::<*mut c_void>::uninit();
                if GetAce(dacl, index, ace.as_mut_ptr()) == 0 {
                    continue;
                }
                // It wrote the ACE's address, as it succeeded.
                let ace = ace.assume_init();
                if ace.is_null() {
                    continue;
                }
                let header = &*(ace as *const ACE_HEADER);
                // ACCESS_ALLOWED_ACE_TYPE.
                let set_here = u32::from(header.AceFlags) & INHERITED_ACE == 0;
                if header.AceType != 0 || !(inherited || set_here) {
                    continue;
                }
                // The SID runs on past the struct, so its address comes from the ACE's own
                // pointer, not a reference to the struct.
                let allowed = ace as *const ACCESS_ALLOWED_ACE;
                let ace_sid = (&raw const (*allowed).SidStart).cast_mut().cast();
                if (*allowed).Mask & mask == mask && EqualSid(ace_sid, sid.as_psid()) != 0 {
                    found = true;
                    break;
                }
            }
        }
        LocalFree(descriptor as HLOCAL);
        Ok(found)
    }
}

/// A sandboxed process, and the job that holds it and everything it starts.
pub(crate) struct Child {
    process: OwnedHandle,
    job: OwnedHandle,
    id: u32,
}

pub(crate) fn spawn(
    command: &Command,
    policy: &Policy,
    report: Report<'_>,
) -> Result<crate::Child> {
    let container = container(&policy.name)?;
    let (mut capabilities, unreadable) = grant_all(policy, report)?;
    // The internet, but not the local network, which is privateNetworkClientServer, nor the
    // machine's own ports, which no AppContainer reaches without an exemption.
    if policy.network {
        capabilities.push(derive_capability("internetClient")?);
    }
    let mut attributes: Vec<SID_AND_ATTRIBUTES> = capabilities
        .iter()
        .map(|sid| SID_AND_ATTRIBUTES {
            Sid: sid.as_psid(),
            // SE_GROUP_ENABLED.
            Attributes: 4,
        })
        .collect();
    let security = SECURITY_CAPABILITIES {
        AppContainerSid: container.as_psid(),
        Capabilities: attributes.as_mut_ptr(),
        CapabilityCount: attributes.len() as u32,
        Reserved: 0,
    };
    let child = start(command, Some(&security))?;
    Ok(crate::Child {
        unreadable,
        ..child
    })
}

/// Starts `command` with no sandbox.
pub(crate) fn spawn_unconfined(command: &Command) -> Result<crate::Child> {
    start(command, None)
}

/// Starts `command` in the AppContainer `security` describes, or outside one without it, in a job
/// of its own.
fn start(command: &Command, security: Option<&SECURITY_CAPABILITIES>) -> Result<crate::Child> {
    let (stdin, stdin_writer) = io::pipe()?;
    let (stdout_reader, stdout) = io::pipe()?;
    let stderr = match command.stderr {
        Stderr::Inherit => own_stderr().map_or_else(null_device, Ok)?,
        Stderr::Null => null_device()?,
        Stderr::Output => stdout.try_clone()?.into(),
    };
    let (stdin, stdout): (OwnedHandle, OwnedHandle) = (stdin.into(), stdout.into());
    let job = job(security.is_some())?;

    let inherited: [HANDLE; 3] = [
        stdin.as_raw_handle(),
        stdout.as_raw_handle(),
        stderr.as_raw_handle(),
    ];
    let jobs: [HANDLE; 1] = [job.as_raw_handle()];
    let mut list = AttributeList::new(3)?;
    // SAFETY: each value outlives the list, which CreateProcessW reads before it's dropped.
    unsafe {
        if let Some(security) = security {
            list.set(
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
                (&raw const *security).cast(),
                size_of::<SECURITY_CAPABILITIES>(),
            )?;
        }
        list.set(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            inherited.as_ptr().cast(),
            size_of::<[HANDLE; 3]>(),
        )?;
        list.set(
            PROC_THREAD_ATTRIBUTE_JOB_LIST,
            jobs.as_ptr().cast(),
            size_of::<[HANDLE; 1]>(),
        )?;
    }

    // SAFETY: STARTUPINFOEXW is plain data, which zeroes make empty.
    let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = stdin.as_raw_handle();
    startup.StartupInfo.hStdOutput = stdout.as_raw_handle();
    startup.StartupInfo.hStdError = stderr.as_raw_handle();
    startup.lpAttributeList = list.as_ptr();

    let program = wide(&command.program);
    let mut line = command_line(&command.program, &command.args);
    let environment = environment_block(&command.environment());
    let directory = command.current_dir.as_deref().map(wide);
    // SAFETY: PROCESS_INFORMATION is plain data.
    let mut info: PROCESS_INFORMATION = unsafe { zeroed() };
    // Any program Tarkka starts meanwhile inherits these too, as std's Command does every
    // handle that may be inherited, which would keep the pipes open after the sandbox ends. So
    // they may be inherited only for as short a time as can be.
    let inheriting = [&stdin, &stdout, &stderr]
        .into_iter()
        .try_for_each(|handle| inherit(handle, true));
    // SAFETY: every string ends in nul, and the block in two.
    let made = inheriting.is_ok()
        && unsafe {
            CreateProcessW(
                program.as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                1,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                environment.as_ptr().cast(),
                directory
                    .as_ref()
                    .map_or(null(), |directory| directory.as_ptr()),
                &startup.StartupInfo,
                &mut info,
            )
        } != 0;
    let error = io::Error::last_os_error();
    for handle in [&stdin, &stdout, &stderr] {
        inherit(handle, false).ok();
    }
    drop((stdin, stdout, stderr));
    inheriting?;
    if !made {
        return Err(error).context("Windows didn't start it");
    }
    // SAFETY: CreateProcessW returned these handles for Tarkka to close.
    let (process, _thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(info.hProcess as RawHandle),
            OwnedHandle::from_raw_handle(info.hThread as RawHandle),
        )
    };
    Ok(crate::Child {
        stdin: Some(stdin_writer),
        stdout: Some(stdout_reader),
        unreadable: Vec::new(),
        inner: Child {
            process,
            job,
            id: info.dwProcessId,
        },
    })
}

impl Child {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn kill(&mut self) -> io::Result<()> {
        // SAFETY: the job's handle is open.
        if unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.wait_for(INFINITE)
            .map(|status| status.expect("an endless wait ends with an exit"))
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.wait_for(0)
    }

    pub fn on_exit(&self, exited: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let process = self.process.try_clone()?;
        thread::Builder::new()
            .name("sandbox exit".into())
            .spawn(move || {
                // SAFETY: the copy of the process's handle is open until the thread ends.
                if unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) }
                    == WAIT_OBJECT_0
                {
                    exited();
                }
            })?;
        Ok(())
    }

    fn wait_for(&self, milliseconds: u32) -> io::Result<Option<ExitStatus>> {
        // SAFETY: the process's handle is open.
        unsafe {
            match WaitForSingleObject(self.process.as_raw_handle(), milliseconds) {
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    if GetExitCodeProcess(self.process.as_raw_handle(), &mut code) == 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(Some(ExitStatus::from_raw(code)))
                }
                WAIT_TIMEOUT => Ok(None),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}

/// A job that ends what it holds when its last handle closes, as when Tarkka goes away. One that's
/// `confined` also keeps it off the clipboard, the desktop and other programs' windows.
fn job(confined: bool) -> Result<OwnedHandle> {
    // SAFETY: the information structs are plain data, set as their classes say.
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let job = OwnedHandle::from_raw_handle(job as RawHandle);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        if SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
            || (confined
                && SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectBasicUIRestrictions,
                    (&raw const ui).cast(),
                    size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
                ) == 0)
        {
            return Err(io::Error::last_os_error().into());
        }
        Ok(job)
    }
}

/// A list of the attributes a process starts with.
struct AttributeList(Vec<usize>);

impl AttributeList {
    fn new(count: u32) -> Result<Self> {
        let mut size = 0;
        // SAFETY: the first call only says how large the list is, and the second fills a buffer
        // that large, aligned for pointers.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size);
            let mut buffer = vec![0_usize; size.div_ceil(size_of::<usize>())];
            if InitializeProcThreadAttributeList(buffer.as_mut_ptr().cast(), count, 0, &mut size)
                == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            // Only now, as dropping it deletes the list.
            Ok(Self(buffer))
        }
    }

    fn as_ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }

    /// # Safety
    ///
    /// `value` must point at `size` bytes that outlive the list's use.
    unsafe fn set(&mut self, attribute: u32, value: *const c_void, size: usize) -> Result<()> {
        // SAFETY: as the caller promises.
        let set = unsafe {
            UpdateProcThreadAttribute(
                self.as_ptr(),
                0,
                attribute as usize,
                value,
                size,
                null_mut(),
                null(),
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: the list was initialized.
        unsafe { DeleteProcThreadAttributeList(self.as_ptr()) };
    }
}

/// Lets a program Tarkka starts inherit `handle`, or stops it.
fn inherit(handle: &OwnedHandle, inherited: bool) -> Result<()> {
    let flags = if inherited { HANDLE_FLAG_INHERIT } else { 0 };
    // SAFETY: the handle is open.
    if unsafe { SetHandleInformation(handle.as_raw_handle(), HANDLE_FLAG_INHERIT, flags) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

/// A copy of Tarkka's own standard error, if it has one.
fn own_stderr() -> Option<OwnedHandle> {
    // SAFETY: GetStdHandle returns a handle Tarkka doesn't own, so it's copied.
    unsafe {
        let handle = GetStdHandle(STD_ERROR_HANDLE);
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let borrowed = std::os::windows::io::BorrowedHandle::borrow_raw(handle as RawHandle);
        borrowed.try_clone_to_owned().ok()
    }
}

/// The null device, to write into.
fn null_device() -> Result<OwnedHandle> {
    let name = wide("NUL");
    // SAFETY: the name ends in nul.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null::<SECURITY_ATTRIBUTES>(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: CreateFileW returned it for Tarkka to close.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle as RawHandle) })
}

/// Makes `link` a junction to `target`.
pub(crate) fn junction(link: &Path, target: &Path) -> Result<()> {
    fs::create_dir(link)?;
    let made = (|| -> Result<()> {
        let target = std::path::absolute(target)?;
        let text = target.to_string_lossy();
        let plain = text.strip_prefix(r"\\?\").unwrap_or(&text);
        let substitute: Vec<u16> = OsStr::new(&format!(r"\??\{plain}")).encode_wide().collect();
        let name_bytes = u16::try_from(substitute.len() * 2)?;
        // The mount point reparse buffer: tag, data length and a reserved word, then where the
        // substitute and print names are in the path buffer, then the buffer itself, holding the
        // substitute name and an empty print name, each ending in nul.
        let data_len = 8 + name_bytes + 2 + 2;
        let mut buffer: Vec<u8> = Vec::new();
        buffer.extend_from_slice(&0xA000_0003u32.to_le_bytes());
        buffer.extend_from_slice(&data_len.to_le_bytes());
        buffer.extend_from_slice(&0u16.to_le_bytes());
        for field in [0, name_bytes, name_bytes + 2, 0] {
            buffer.extend_from_slice(&field.to_le_bytes());
        }
        for unit in substitute.iter().chain([&0, &0]) {
            buffer.extend_from_slice(&unit.to_le_bytes());
        }
        let link_wide = wide(link);
        // SAFETY: the name ends in nul, and the buffer is as long as the length passed.
        unsafe {
            let handle = CreateFileW(
                link_wide.as_ptr(),
                GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
                null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error().into());
            }
            let handle = OwnedHandle::from_raw_handle(handle as RawHandle);
            let mut returned = 0;
            if DeviceIoControl(
                handle.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                buffer.as_ptr().cast(),
                buffer.len() as u32,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error().into());
            }
        }
        Ok(())
    })();
    if made.is_err() {
        fs::remove_dir(link).ok();
    }
    made.with_context(|| format!("Couldn't link {} to {}", link.display(), target.display()))
}

/// `program` and `args` as one command line, quoted as programs that split it the usual way read
/// it back.
fn command_line(program: &Path, args: &[OsString]) -> Vec<u16> {
    let mut line = Vec::new();
    quote(program.as_os_str(), &mut line);
    for arg in args {
        line.push(u16::from(b' '));
        quote(arg, &mut line);
    }
    line.push(0);
    line
}

fn quote(arg: &OsStr, line: &mut Vec<u16>) {
    let units: Vec<u16> = arg.encode_wide().collect();
    let plain = !units.is_empty()
        && !units.iter().any(|&unit| {
            unit == u16::from(b' ') || unit == u16::from(b'\t') || unit == u16::from(b'"')
        });
    if plain {
        line.extend(units);
        return;
    }
    line.push(u16::from(b'"'));
    let mut backslashes = 0;
    for unit in units {
        if unit == u16::from(b'\\') {
            backslashes += 1;
        } else {
            // Backslashes before a quote are doubled, and the quote escaped.
            if unit == u16::from(b'"') {
                line.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes + 1));
            }
            backslashes = 0;
        }
        line.push(unit);
    }
    // Backslashes before the closing quote are doubled.
    line.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes));
    line.push(u16::from(b'"'));
}

/// `env` as CreateProcessW takes it: each `name=value` ending in nul, then one more nul.
fn environment_block(env: &[(OsString, OsString)]) -> Vec<u16> {
    let mut block = Vec::new();
    for (key, value) in env {
        block.extend(key.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests;
