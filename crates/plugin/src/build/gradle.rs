//! Runs a worktree's Gradle wrapper, with a home for Gradle of the repository's own.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use anyhow::Result;
use plugin_protocol::{BuildError, host};
use sandbox::folders::read_file_itself;

use super::{Built, Cancelled, WorktreeBuilds, jdk, last_lines, quoted};
use crate::folders::Found;

const WRAPPER: &str = "gradle/wrapper/gradle-wrapper";

impl WorktreeBuilds {
    /// Runs the wrapper as `call` says, or gives why not.
    pub(super) fn gradle(&self, call: host::RunGradle, cancelled: Cancelled<'_>) -> Result<Built> {
        // Not through a link, which could lead to a file of the user's.
        let properties = read_file_itself(&self.worktree.join(format!("{WRAPPER}.properties")));
        let (Some(properties), true) = (
            properties,
            self.worktree.join(format!("{WRAPPER}.jar")).is_file(),
        ) else {
            return Ok(Err(BuildError::NoWrapper));
        };
        let properties = String::from_utf8_lossy(&properties);
        let jdks = self.jdks();
        let choose = |jdks: &[Found]| jdk::for_gradle(&properties, jdks, call.jdk.as_deref());
        if let Err(needed) = choose(&jdks) {
            return Ok(Err(BuildError::NoJdk(needed)));
        }
        let _lock = self.lock(&self.folders.build, cancelled)?;
        self.copy(call.files, Vec::new(), cancelled)?;
        let command = |jdk: &Path, jdks: &[PathBuf]| Ok(self.gradle_command(jdk, jdks, &call.args));
        self.run_on(jdks, choose, command, what_went_wrong, cancelled)
    }

    pub(super) fn gradle_command(
        &self,
        jdk: &Path,
        jdks: &[PathBuf],
        args: &[String],
    ) -> sandbox::Command {
        let shared = &self.folders.gradle;
        let maven = self.user_repository();
        let mut options = String::new();
        // What `mavenLocal()` means. Without a sandbox, a build would otherwise find the user's in
        // their home folder, even when they turned it off.
        let none = (!self.sandboxed).then(|| shared.join("no-repository"));
        if let Some(maven) = maven.as_ref().or(none.as_ref()) {
            options += &format!(" -Dmaven.repo.local={}", quoted(maven));
        }
        if cfg!(unix) {
            // With its native code, Gradle's own process leaves the process group it's stopped by.
            options += " -Dorg.gradle.native=false";
        }
        let mut command = self.java(jdk, jdks, shared, maven.as_slice(), &options);
        let listed: Vec<_> = (jdks.iter())
            .map(|jdk| jdk.display().to_string())
            .filter(|jdk| !jdk.contains(','))
            .collect();
        let mut home = OsString::from("-Dorg.gradle.java.home=");
        home.push(jdk);
        command
            .env("GRADLE_USER_HOME", shared.join("home"))
            // The wrapper itself needs little.
            .args(["-Xmx64m", "-Dorg.gradle.appname=gradlew", "-cp"])
            .arg(self.project().join(format!("{WRAPPER}.jar")))
            .arg("org.gradle.wrapper.GradleWrapperMain")
            // A daemon would outlive the build, and end with the sandbox anyway.
            .args(["--no-daemon", "--console=plain"])
            .arg(home)
            .arg(format!(
                "-Porg.gradle.java.installations.paths={}",
                listed.join(",")
            ))
            .args(self.args(args));
        command
    }
}

/// What a failed build's `output` says went wrong: Gradle's own words for it, or else the last
/// lines, as when Gradle couldn't be downloaded.
pub(super) fn what_went_wrong(output: &str) -> String {
    const WRONG: &str = "* What went wrong:";
    match output.rfind(WRONG) {
        Some(at) => {
            let said = &output[at + WRONG.len()..];
            said.split("\n* ").next().unwrap_or(said).trim().to_owned()
        }
        None => last_lines(output),
    }
}
