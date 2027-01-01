//! Which JDK runs a worktree's Gradle, as each version of Gradle runs on only some.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// The first version of Gradle that runs on each version of Java, newest first, from Gradle's
/// compatibility matrix. A Gradle newer than all of these is taken to run on the last.
const RUNS_ON: &[((u32, u32), u32)] = &[
    ((9, 4), 26),
    ((9, 1), 25),
    ((8, 14), 24),
    ((8, 10), 23),
    ((8, 8), 22),
    ((8, 5), 21),
    ((8, 3), 20),
    ((7, 6), 19),
    ((7, 5), 18),
    ((7, 3), 17),
    ((7, 0), 16),
    ((6, 7), 15),
    ((6, 3), 14),
    ((6, 0), 13),
    ((5, 4), 12),
    ((5, 0), 11),
];

/// The oldest JDK the sandbox's agent works in, on Windows.
pub(super) const OLDEST: u32 = 11;

/// The newest of `jdks` with long-term support that runs the Gradle a wrapper's `properties` name,
/// or else the newest that does, or a sentence saying which would.
///
/// Projects are built with those with long-term support. A module that doesn't say which Java it's
/// for is for the one Gradle runs on, so with one newer than the project is built with, those for
/// an older Java can't use it.
pub(super) fn choose(properties: &str, jdks: &[PathBuf]) -> Result<PathBuf, String> {
    let gradle = gradle_version(properties);
    let newest = match gradle {
        Some(gradle) => (RUNS_ON.iter())
            .find(|(first, _)| gradle >= *first)
            .map_or(8, |&(_, java)| java),
        None => RUNS_ON[0].1,
    };
    let oldest = match gradle {
        Some((major, _)) if major >= 9 => 17,
        _ => OLDEST,
    };
    let name = gradle.map_or("Gradle".to_owned(), |(major, minor)| {
        format!("Gradle {major}.{minor}")
    });
    if newest < oldest {
        return Err(format!(
            "The project uses {name}, which is too old for Tarkka to run."
        ));
    }
    (jdks.iter())
        .filter_map(|jdk| Some((java_version(jdk)?, jdk)))
        .filter(|(java, _)| (oldest..=newest).contains(java))
        // The first of those as new, as the one `JAVA_HOME` names is first.
        .rev()
        .max_by_key(|&(java, _)| (has_long_support(java), java))
        .map(|(_, jdk)| jdk.clone())
        .ok_or_else(|| {
            format!(
                "The project uses {name}, which runs on Java {oldest} to {newest}, and no JDK \
                 from {oldest} to {newest} was found on this machine."
            )
        })
}

/// Whether this version of Java has long-term support, as every fourth since 17 does.
fn has_long_support(java: u32) -> bool {
    java == 11 || java >= 17 && (java - 17).is_multiple_of(4)
}

/// The major and minor version of the Gradle that `properties` say to download, as in
/// `distributionUrl=https\://services.gradle.org/distributions/gradle-9.3.1-bin.zip`.
fn gradle_version(properties: &str) -> Option<(u32, u32)> {
    let url = (properties.lines())
        .filter_map(|line| line.trim().split_once('='))
        .find_map(|(key, value)| (key.trim() == "distributionUrl").then_some(value))?;
    let name = url.rsplit('/').next()?.strip_prefix("gradle-")?;
    let mut numbers = name.split(|c: char| !c.is_ascii_digit());
    let mut next = || numbers.next()?.parse().ok();
    Some((next()?, next()?))
}

/// The Java version of the JDK at `jdk`, such as 21, or 8 for `1.8.0`.
pub(super) fn java_version(jdk: &Path) -> Option<u32> {
    let release = fs::read_to_string(jdk.join("release")).ok()?;
    let version = (release.lines())
        .find_map(|line| line.strip_prefix("JAVA_VERSION="))?
        .trim()
        .trim_matches('"');
    let mut parts = version.split(|c: char| !c.is_ascii_digit());
    match parts.next()?.parse().ok()? {
        1 => parts.next()?.parse().ok(),
        major => Some(major),
    }
}
