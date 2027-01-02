//! A Seatbelt profile, which `sandbox-exec` applies before it runs the program.
//!
//! The profile denies everything, network included, then lets the program read the system and
//! what it's given, and change only what it's given. Paths reach it as parameters, so none is
//! ever read as part of the profile.

use std::{ffi::OsString, fmt::Write as _, os::unix::fs::PermissionsExt as _, path::PathBuf};

use anyhow::{Result, bail};

pub(crate) use crate::unix::{Child, spawn_unconfined};
use crate::{Command, Policy, Report, unix};

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// What every program needs, before the folders a policy adds.
const BASE: &str = r#"(version 1)
(deny default)
(allow process-fork)
(allow process-exec)
(allow signal (target same-sandbox))
(allow sysctl-read)
(allow file-read-metadata)
(allow mach-lookup
  (global-name "com.apple.system.opendirectoryd.libinfo")
  (global-name "com.apple.system.logger")
  (global-name "com.apple.system.notification_center")
  (global-name "com.apple.logd")
  (global-name "com.apple.diagnosticd")
  (global-name "com.apple.trustd.agent"))
(allow file-read*
  (literal "/")
  (subpath "/usr")
  (subpath "/bin")
  (subpath "/sbin")
  (subpath "/System")
  (subpath "/Library/Apple")
  (subpath "/Library/Developer")
  (subpath "/Library/Preferences")
  (subpath "/Applications/Xcode.app")
  (subpath "/opt/homebrew")
  (subpath "/private/etc")
  (subpath "/private/var/db/dyld")
  (subpath "/private/var/db/timezone")
  (literal "/dev/random")
  (literal "/dev/urandom")
  (literal "/dev/zero")
  (literal "/dev/dtracehelper"))
(allow file-read* file-write-data
  (literal "/dev/null")
  (literal "/dev/dtracehelper"))
"#;

/// What reaching the internet takes: sockets, name lookups, and the certificates TLS checks
/// against.
const NETWORK: &str = r#"(allow system-socket)
(allow network-outbound (remote ip))
(allow network-outbound (literal "/private/var/run/mDNSResponder"))
(allow mach-lookup
  (global-name "com.apple.dnssd.service")
  (global-name "com.apple.SystemConfiguration.configd")
  (global-name "com.apple.SystemConfiguration.DNSConfiguration")
  (global-name "com.apple.trustd"))
(allow file-read*
  (subpath "/Library/Keychains")
  (subpath "/private/var/run/resolv.conf")
  (subpath "/private/var/db/mds"))
"#;

/// What a program that may listen needs. Other machines can connect to it too, which Seatbelt can't
/// prevent: it checks a socket as it starts to listen, not who then connects, and its `localhost`
/// is each of this machine's addresses, not only the loopback one. That gives a program little, as
/// only one that reaches the internet is let listen, and it could connect to those machines itself.
const LISTEN: &str = r#"(allow network-bind (local ip "*:*"))
(allow network-inbound (local ip "*:*"))
"#;

/// Nothing takes long to set up here, so `_report` is never told anything.
pub(crate) fn spawn(
    command: &Command,
    policy: &Policy,
    _report: Report<'_>,
) -> Result<crate::Child> {
    // `sandbox-exec` starts whatever it's given, and only then fails to run a program that isn't
    // there, which would look like the program starting and ending at once.
    let runnable = std::fs::metadata(&command.program)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0);
    if !runnable {
        bail!("there's no program to run at {}", command.program.display());
    }
    let mut profile = BASE.to_owned();
    if policy.network {
        profile.push_str(NETWORK);
    }
    if policy.listen {
        profile.push_str(LISTEN);
    }
    let mut args: Vec<OsString> = Vec::new();
    let mut add = |rule: &str, key: &str, path: &PathBuf| {
        // Seatbelt matches the real path, with links such as /var and /tmp followed.
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let mut define = OsString::from(format!("-D{key}="));
        define.push(path.as_os_str());
        args.push(define);
        writeln!(profile, "(allow {rule} (subpath (param \"{key}\")))").ok();
    };
    for (index, path) in policy.read.iter().enumerate() {
        add("file-read*", &format!("READ_{index}"), path);
    }
    for (index, path) in policy.write.iter().enumerate() {
        add("file-read* file-write*", &format!("WRITE_{index}"), path);
    }
    // After what's allowed, as the last rule that matches wins.
    for (index, path) in command.hidden.iter().enumerate() {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let key = format!("HIDDEN_{index}");
        let mut define = OsString::from(format!("-D{key}="));
        define.push(path.as_os_str());
        args.push(define);
        writeln!(
            profile,
            "(deny file-read* file-read-metadata (literal (param \"{key}\")))"
        )
        .ok();
    }
    args.push("-p".into());
    args.push(profile.into());
    args.push(command.program.clone().into_os_string());
    args.extend(command.args.iter().cloned());
    let (std, stdin, stdout) = unix::std_command(command, SANDBOX_EXEC.as_ref(), &args)?;
    Ok(unix::start(std, stdin, stdout)?)
}
