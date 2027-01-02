//! Landlock limits which files the process opens, and a seccomp filter refuses it any socket, or
//! with network, any Unix socket.
//!
//! Both are set between fork and exec, where only calls that are safe after fork may run, so the
//! rules and the filter are made beforehand and the child only applies them.

#![expect(
    unsafe_code,
    reason = "Landlock, seccomp and the steps after fork call the kernel through libc"
)]

use std::{
    ffi::CString,
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, process::CommandExt as _},
    },
    path::Path,
};

use anyhow::{Context as _, Result, bail};

pub(crate) use crate::unix::{Child, spawn_unconfined};
use crate::{Command, Policy, Report, unix};

// Landlock's file rights, by the ABI version that added them.
const EXECUTE: u64 = 1 << 0;
const WRITE_FILE: u64 = 1 << 1;
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
const REFER: u64 = 1 << 13;
const TRUNCATE: u64 = 1 << 14;
const IOCTL_DEV: u64 = 1 << 15;
/// Every right ABI 1 has, `EXECUTE` through `MAKE_SYM`.
const ABI_1: u64 = (1 << 13) - 1;
/// The rights a rule for a file, rather than a folder, may hold.
const FILE_RIGHTS: u64 = EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE | IOCTL_DEV;
const READ: u64 = EXECUTE | READ_FILE | READ_DIR;

const CREATE_RULESET_VERSION: u32 = 1 << 0;
const RULE_PATH_BENEATH: libc::c_int = 1;

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
}

#[repr(C, packed)]
struct PathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

/// What every program needs to read: the system's programs, libraries and settings, and the
/// devices anything may use.
const SYSTEM_READ: &[&str] = &[
    "/usr",
    "/lib",
    "/lib32",
    "/lib64",
    "/bin",
    "/sbin",
    "/etc",
    "/opt",
    "/nix/store",
    "/run/current-system",
    "/proc",
    "/sys/devices/system/cpu",
    "/sys/fs/cgroup",
    "/dev/random",
    "/dev/urandom",
    "/dev/zero",
];
const SYSTEM_WRITE: &[&str] = &["/dev/null", "/dev/full"];
/// Which name servers to ask, which a program that may reach the internet reads.
const RESOLV_CONF: &str = "/etc/resolv.conf";

/// Whether `path` leads into a folder every program here may read.
pub(crate) fn reads_anyway(path: &Path) -> bool {
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let path = real(path);
    (SYSTEM_READ.iter()).any(|folder| path.starts_with(real(Path::new(folder))))
}

/// Nothing takes long to set up here, so `_report` is never told anything.
pub(crate) fn spawn(
    command: &Command,
    policy: &Policy,
    _report: Report<'_>,
) -> Result<crate::Child> {
    let ruleset = ruleset(policy)?;
    let filter = call_filter(policy.network, command.stays_in_group);
    let (mut std, stdin, stdout) = unix::std_command(command, &command.program, &command.args)?;
    let ruleset_fd = ruleset.as_raw_fd();
    let filter_address = filter.as_ptr() as usize;
    let filter_len = u16::try_from(filter.len())?;
    // SAFETY: the closure runs between fork and exec, and only makes system calls, on a ruleset
    // and a filter made before the fork, which live until `spawn` returns.
    unsafe {
        std.pre_exec(move || {
            let program = libc::sock_fprog {
                len: filter_len,
                filter: filter_address as *mut libc::sock_filter,
            };
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
                || libc::syscall(libc::SYS_landlock_restrict_self, ruleset_fd, 0) != 0
                || libc::prctl(
                    libc::PR_SET_SECCOMP,
                    libc::SECCOMP_MODE_FILTER,
                    &raw const program,
                ) != 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = unix::start(std, stdin, stdout)?;
    drop(ruleset);
    drop(filter);
    Ok(child)
}

/// A Landlock ruleset that lets the process read what `policy` and the system need, and change
/// only what `policy` says.
fn ruleset(policy: &Policy) -> Result<OwnedFd> {
    // SAFETY: asking for the ABI version takes no attributes.
    let abi = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<RulesetAttr>(),
            0,
            CREATE_RULESET_VERSION,
        )
    };
    if abi < 1 {
        bail!(
            "this system's kernel has no Landlock, which Tarkka needs to keep the program to the \
             folders it's given. Landlock is in Linux 5.13 and later, and some systems turn it on \
             with lsm=landlock"
        );
    }
    let mut handled = ABI_1;
    if abi >= 2 {
        handled |= REFER;
    }
    if abi >= 3 {
        handled |= TRUNCATE;
    }
    if abi >= 5 {
        handled |= IOCTL_DEV;
    }
    let attr = RulesetAttr {
        handled_access_fs: handled,
    };
    // SAFETY: the attributes are as long as the size given.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &raw const attr,
            size_of::<RulesetAttr>(),
            0,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error()).context("Couldn't make a Landlock ruleset");
    }
    // SAFETY: the call returned a new descriptor for Tarkka to close.
    let ruleset = unsafe { OwnedFd::from_raw_fd(i32::try_from(fd)?) };
    let system_read = SYSTEM_READ.iter().map(Path::new);
    for path in system_read.chain(policy.read.iter().map(|path| path.as_path())) {
        allow(&ruleset, path, READ & handled)?;
    }
    // Often a link into /run, as to systemd-resolved's settings, which the rule follows. Without
    // it, names are looked up at 127.0.0.1, where nothing may answer.
    if policy.network {
        allow(&ruleset, Path::new(RESOLV_CONF), READ & handled)?;
    }
    let system_write = SYSTEM_WRITE.iter().map(Path::new);
    for path in system_write.chain(policy.write.iter().map(|path| path.as_path())) {
        allow(&ruleset, path, handled)?;
    }
    Ok(ruleset)
}

/// Lets what's at `path`, and under it, be used as `rights` says. Leaves out a path that isn't
/// there.
fn allow(ruleset: &OwnedFd, path: &Path, rights: u64) -> Result<()> {
    let Ok(name) = CString::new(path.as_os_str().as_bytes()) else {
        bail!("{} has a nul in it", path.display());
    };
    // SAFETY: the name ends in nul.
    let fd = unsafe { libc::open(name.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    if fd < 0 {
        return Ok(());
    }
    // SAFETY: open returned a new descriptor for Tarkka to close.
    let parent = unsafe { OwnedFd::from_raw_fd(fd) };
    let rights = if path.is_dir() {
        rights
    } else {
        rights & FILE_RIGHTS
    };
    let attr = PathBeneathAttr {
        allowed_access: rights,
        parent_fd: parent.as_raw_fd(),
    };
    // SAFETY: the attributes are the ones the rule type takes.
    let added = unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            ruleset.as_raw_fd(),
            RULE_PATH_BENEATH,
            &raw const attr,
            0,
        )
    };
    if added != 0 {
        return Err(io::Error::last_os_error())
            .with_context(|| format!("Couldn't let the sandbox use {}", path.display()));
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
const AUDIT_ARCH: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
const AUDIT_ARCH: u32 = 0xC000_00B7;

const LD_W_ABS: u16 = 0x20;
const AND_K: u16 = 0x54;
const JEQ_K: u16 = 0x15;
const JGE_K: u16 = 0x35;
const RET_K: u16 = 0x06;
const RET_ALLOW: u32 = 0x7fff_0000;
const RET_ERRNO: u32 = 0x0005_0000;
/// Where `seccomp_data` holds the system call's number, the architecture it was made for, and the
/// low halves of its first two arguments.
const NR: u32 = 0;
const ARCH: u32 = 4;
const ARG_0: u32 = 16;
const ARG_1: u32 = 24;
/// Where x86-64's x32 system calls start, which the same architecture reports.
const X32: u32 = 0x4000_0000;
/// The bits of a socket's type that say its kind, below flags such as `SOCK_CLOEXEC`.
const SOCK_TYPE_MASK: u32 = 0xf;

/// Where a filter's instruction goes on to when a test is true or false.
#[derive(Clone, Copy)]
enum To {
    Next,
    Allow,
    Refuse,
    /// Checking a socket pair's type.
    Pair,
}

/// A seccomp filter that refuses every new socket, of any kind, and io_uring, which can make
/// them too, or with `network`, all but internet sockets and netlink, which name lookups use, so
/// none reaches another program, as a Unix socket can, such as the session bus. Pipes and stream
/// socket pairs still work, but not datagram ones, as one end can be connected to another
/// program's datagram socket, such as journald's. It also refuses the kernel's keyrings, which
/// can hold the user's secrets, and System V's shared memory, queues and semaphores, which
/// another program's may be reached through by number, and with `in_group`, leaving the process
/// group. A call made for another architecture is refused.
fn call_filter(network: bool, in_group: bool) -> Vec<libc::sock_filter> {
    use To::{Allow, Next, Pair, Refuse};
    let mut refused = vec![
        libc::SYS_io_uring_setup,
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_shmget,
        libc::SYS_shmat,
        libc::SYS_shmctl,
        libc::SYS_msgget,
        libc::SYS_msgsnd,
        libc::SYS_msgrcv,
        libc::SYS_msgctl,
        libc::SYS_semget,
        libc::SYS_semop,
        libc::SYS_semtimedop,
        libc::SYS_semctl,
    ];
    if !network {
        refused.push(libc::SYS_socket);
    }
    if in_group {
        refused.extend([libc::SYS_setsid, libc::SYS_setpgid]);
    }
    let mut program = vec![
        (LD_W_ABS, Next, Next, ARCH),
        (JEQ_K, Next, Refuse, AUDIT_ARCH),
        (LD_W_ABS, Next, Next, NR),
        (JGE_K, Refuse, Next, X32),
    ];
    program.extend(
        refused
            .into_iter()
            .map(|call| (JEQ_K, Refuse, Next, call as u32)),
    );
    if network {
        program.extend([
            (JEQ_K, Pair, Next, libc::SYS_socketpair as u32),
            (JEQ_K, Next, Allow, libc::SYS_socket as u32),
            (LD_W_ABS, Next, Next, ARG_0),
            (JEQ_K, Allow, Next, libc::AF_INET as u32),
            (JEQ_K, Allow, Next, libc::AF_INET6 as u32),
            (JEQ_K, Allow, Refuse, libc::AF_NETLINK as u32),
        ]);
    } else {
        program.push((JEQ_K, Pair, Allow, libc::SYS_socketpair as u32));
    }
    let pair = program.len();
    // A socket pair's kind. Unix sockets make a raw one a datagram one.
    program.extend([
        (LD_W_ABS, Next, Next, ARG_1),
        (AND_K, Next, Next, SOCK_TYPE_MASK),
        (JEQ_K, Allow, Next, libc::SOCK_STREAM as u32),
        (JEQ_K, Allow, Refuse, libc::SOCK_SEQPACKET as u32),
        (RET_K, Next, Next, RET_ALLOW),
        (RET_K, Next, Next, RET_ERRNO | libc::EACCES as u32),
    ]);
    let (allow, refuse) = (program.len() - 2, program.len() - 1);
    let jump = |from: usize, to: To| {
        let target = match to {
            Next => from + 1,
            Allow => allow,
            Refuse => refuse,
            Pair => pair,
        };
        u8::try_from(target - (from + 1)).expect("a filter jumps less than 256 forward")
    };
    program
        .into_iter()
        .enumerate()
        .map(|(at, (code, jt, jf, k))| libc::sock_filter {
            code,
            jt: jump(at, jt),
            jf: jump(at, jf),
            k,
        })
        .collect()
}
