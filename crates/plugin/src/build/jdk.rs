//! Which JDK runs a worktree's build, as each version of Gradle and Maven runs on only some.

use std::{
    fs,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

use crate::folders::Found;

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

/// The one of `jdks` called `wanted`, if it runs the Gradle a wrapper's `properties` name. When none
/// is wanted, the newest with long-term support that does, or else the newest that does. When
/// there's none, a sentence saying which would.
pub(super) fn for_gradle(
    properties: &str,
    jdks: &[Found],
    wanted: Option<&str>,
) -> Result<PathBuf, String> {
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
    if let Some(wanted) = wanted {
        // Gradle newer than the matrix may run on newer JDKs too, which whoever wants one can try.
        let is_known = gradle.is_some_and(|gradle| gradle < RUNS_ON[0].0);
        let newest = if is_known { newest } else { u32::MAX };
        return named(wanted, &name, oldest..=newest, jdks);
    }
    choose(&name, oldest..=newest, jdks)
}

/// The one of `jdks` that runs the Maven called `version`, as [`for_gradle`] chooses one for Gradle.
/// Maven says only the oldest it runs on.
pub(super) fn for_maven(
    version: &str,
    jdks: &[Found],
    wanted: Option<&str>,
) -> Result<PathBuf, String> {
    let major: u32 = (version.split('.').next())
        .and_then(|major| major.parse().ok())
        .unwrap_or(3);
    let oldest = if major >= 4 { 17 } else { OLDEST };
    let name = format!("Maven {version}");
    match wanted {
        Some(wanted) => named(wanted, &name, oldest..=u32::MAX, jdks),
        None => choose(&name, oldest..=u32::MAX, jdks),
    }
}

/// The one of `jdks` called `wanted`, if it's in `runs_on`, or a sentence saying why it can't run
/// the build tool called `name`.
fn named(
    wanted: &str,
    name: &str,
    runs_on: RangeInclusive<u32>,
    jdks: &[Found],
) -> Result<PathBuf, String> {
    let jdk = (jdks.iter())
        .find(|jdk| jdk.name.as_deref() == Some(wanted))
        .ok_or_else(|| format!("The JDK {wanted} isn't on this machine any more."))?;
    match java_version(&jdk.path) {
        Some(java) if !runs_on.contains(&java) => Err(format!(
            "The project uses {name}, which Tarkka runs on Java {}, and {wanted} is Java {java}.",
            range(&runs_on)
        )),
        _ => Ok(jdk.path.clone()),
    }
}

/// `versions` of Java in words.
fn range(versions: &RangeInclusive<u32>) -> String {
    let oldest = versions.start();
    match *versions.end() {
        u32::MAX => format!("{oldest} or later"),
        newest => format!("{oldest} to {newest}"),
    }
}

/// The newest of `jdks` in `runs_on` with long-term support, or else the newest in it, or a
/// sentence saying there's none for the build tool called `name`.
///
/// Projects are built with those with long-term support. A module that doesn't say which Java it's
/// for is for the one its build runs on, so with one newer than the project is built with, those
/// for an older Java can't use it.
fn choose(name: &str, runs_on: RangeInclusive<u32>, jdks: &[Found]) -> Result<PathBuf, String> {
    (jdks.iter())
        .filter_map(|jdk| Some((java_version(&jdk.path)?, &jdk.path)))
        .filter(|(java, _)| runs_on.contains(java))
        // The first of those as new, as the one `JAVA_HOME` names is first.
        .rev()
        .max_by_key(|&(java, _)| (has_long_support(java), java))
        .map(|(_, jdk)| jdk.clone())
        .ok_or_else(|| {
            let range = range(&runs_on);
            format!(
                "The project uses {name}, which runs on Java {range}, and no JDK of Java {range} \
                 was found on this machine."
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
