//! Runs Maven on a worktree, with a local repository of its repository's own.
//!
//! `mvnw` needs a shell, or PowerShell on Windows, and most projects have it without its jar, so
//! Tarkka finds the Maven it names itself, and starts that with Java as its `mvn` script would.
//! It's one on this machine when that's the same version, and otherwise downloaded, by the rules
//! in the `download` module, as a pull request can change where from.
//!
//! What runs is a copy, which no build may change, without the settings beside an installed one,
//! as those can hold a company's credentials.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use plugin_protocol::{BuildError, DownloadError, host};
use sandbox::folders::read_file_itself;

use super::{Built, Cancelled, WorktreeBuilds, jdk, last_lines};
use crate::{
    archive,
    download::MAX_FILE,
    folders::{Found, Places},
    install,
};

/// What the project's wrapper downloads.
const WRAPPER: &str = ".mvn/wrapper/maven-wrapper.properties";
/// The project's own options for the JVM Maven runs in.
const JVM_CONFIG: &str = ".mvn/jvm.config";
/// The settings Tarkka gives Maven, in the build's folder.
const SETTINGS: &str = "maven-settings.xml";
/// What Maven's own settings have since 3.8.1, which refuses to download over plain HTTP, where
/// anyone on the network could answer.
const NO_PLAIN_HTTP: &str = "<mirrors><mirror><id>maven-default-http-blocker</id>\
                             <mirrorOf>external:http:*</mirrorOf><url>http://0.0.0.0/</url>\
                             <blocked>true</blocked></mirror></mirrors>";
const NO_MAVEN: &str = "The project has no Maven wrapper that says which Maven it uses, and no \
                        Maven was found on this machine.";

/// The Maven a project's wrapper says to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Wrapper {
    pub url: String,
    /// Such as `3.9.9`, when the URL says.
    pub version: Option<String>,
    /// The download's SHA-256, when it's given.
    pub sha256: Option<String>,
}

impl Wrapper {
    /// What a wrapper's `properties` say to download, as in
    /// `distributionUrl=https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip`.
    pub fn parse(properties: &str) -> Option<Self> {
        let value = |key: &str| {
            (properties.lines())
                .filter_map(|line| line.trim().split_once(['=', ':']))
                .find(|(name, _)| name.trim() == key)
                // A properties file may escape a colon.
                .map(|(_, value)| value.trim().replace('\\', ""))
        };
        let url = value("distributionUrl").filter(|url| !url.is_empty())?;
        let version = (url.rsplit('/').next())
            .and_then(|name| name.strip_prefix("apache-maven-")?.strip_suffix("-bin.zip"))
            .map(str::to_owned);
        let sha256 = value("distributionSha256Sum").filter(|sum| !sum.is_empty());
        Some(Self {
            url,
            version,
            sha256: sha256.map(|sum| sum.to_lowercase()),
        })
    }

    fn name(&self) -> String {
        match &self.version {
            Some(version) => format!("Maven {version}"),
            None => "a Maven of its own".into(),
        }
    }
}

/// The version of the Maven in `home`, such as `3.9.9`, if one is there.
pub(crate) fn version(home: &Path) -> Option<String> {
    classworlds(home)?;
    (fs::read_dir(home.join("lib")).ok()?.flatten()).find_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let version = name.strip_prefix("maven-core-")?.strip_suffix(".jar")?;
        Some(version.to_owned())
    })
}

/// The jar that starts the Maven in `home`.
fn classworlds(home: &Path) -> Option<PathBuf> {
    if !home.join("bin").join("m2.conf").is_file() {
        return None;
    }
    (fs::read_dir(home.join("boot")).ok()?.flatten())
        .map(|entry| entry.path())
        .find(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("plexus-classworlds") && name.ends_with(".jar")
        })
}

/// The Maven in `folder`, which is one, or has one in it, as an archive of one does.
fn home_in(folder: &Path) -> Option<PathBuf> {
    // The Maven Daemon's archive has one a folder further in.
    let mut folders = vec![(folder.to_path_buf(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        if version(&folder).is_some() {
            return Some(folder);
        }
        if depth < 2 {
            let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
            folders.extend(
                (entries.map(|entry| entry.path()))
                    .filter(|path| path.is_dir())
                    .map(|path| (path, depth + 1)),
            );
        }
    }
    None
}

/// Copies what running the Maven at `from` needs to `to`, following links, as a Linux package's
/// are.
fn copy_home(from: &Path, to: &Path) -> Result<()> {
    // Not `settings.xml` or `toolchains.xml`, which are the machine's.
    for part in [
        "bin/m2.conf",
        "boot",
        "lib",
        "conf/logging",
        "conf/maven-system.properties",
        "conf/maven-user.properties",
    ] {
        let source = from.join(part);
        if source.exists() {
            copy_all(&source, &to.join(part))?;
        }
    }
    Ok(())
}

fn copy_all(from: &Path, to: &Path) -> Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let name = entry?.file_name();
            copy_all(&from.join(&name), &to.join(&name))?;
        }
        return Ok(());
    }
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::copy(from, to).with_context(|| format!("Couldn't copy {}", from.display()))?;
    Ok(())
}

/// The settings Maven gets in place of the machine's, which have it look for what it needs in the
/// `user`'s local repository before it downloads it.
pub(super) fn settings(user: Option<&Path>) -> String {
    let mut profile = String::new();
    if let Some(user) = user {
        let url = file_url(user);
        let repository = |tag: &str| {
            let policy = "<enabled>true</enabled><updatePolicy>always</updatePolicy>\
                          <checksumPolicy>ignore</checksumPolicy>";
            format!(
                "<{tag}><id>tarkka-local</id><url>{url}</url><releases>{policy}</releases>\
                 <snapshots>{policy}</snapshots></{tag}>"
            )
        };
        profile = format!(
            "<profiles><profile><id>tarkka</id><repositories>{}</repositories>\
             <pluginRepositories>{}</pluginRepositories></profile></profiles>\
             <activeProfiles><activeProfile>tarkka</activeProfile></activeProfiles>",
            repository("repository"),
            repository("pluginRepository"),
        );
    }
    format!("<settings>{NO_PLAIN_HTTP}{profile}</settings>")
}

/// The settings beside each Maven on this machine, which can hold a company's credentials, so no
/// build may read them.
pub(super) fn installed_settings(places: &Places) -> Vec<PathBuf> {
    (places.mavens().iter())
        .flat_map(|home| {
            ["settings.xml", "toolchains.xml"].map(|name| home.join("conf").join(name))
        })
        .filter(|settings| settings.is_file())
        .collect()
}

/// Why no build may run while one of `settings` may hold a credential, when a build's sandbox
/// `reads` it whatever it's told.
pub(super) fn exposed(settings: &[PathBuf], reads: impl Fn(&Path) -> bool) -> Option<String> {
    let exposed = (settings.iter()).find(|settings| {
        // One Tarkka can't read, a build can't either.
        fs::read(settings).is_ok_and(|text| may_hold_secret(&String::from_utf8_lossy(&text)))
            && reads(settings)
    })?;
    Some(format!(
        "Tarkka doesn't run the project's build, as it could read {}, which may have a password \
         in it. Move what's in it to settings.xml in the .m2 folder in your home folder, which no \
         build can read.",
        exposed.display()
    ))
}

/// Whether Maven's `settings` may hold a credential, outside the comments, where Maven's own show
/// how to give one.
fn may_hold_secret(settings: &str) -> bool {
    let mut parts = settings.split("<!--");
    let mut said = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        // One that doesn't end isn't one.
        said += part.split_once("-->").map_or(part, |(_, after)| after);
    }
    let tags = ["<password", "<passphrase", "<privateKey", "<httpHeaders"];
    tags.iter().any(|tag| said.contains(tag))
}

/// `path` as a `file:` URL, in XML. Only ASCII is encoded, as Maven decodes each byte as a
/// character.
fn file_url(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let mut url = String::from("file:///");
    for c in path.trim_start_matches('/').chars() {
        if c.is_ascii_alphanumeric() || "-._~/:".contains(c) || !c.is_ascii() {
            url.push(c);
        } else {
            url += &format!("%{:02X}", u32::from(c));
        }
    }
    url
}

/// What a failed build's `output` says went wrong: Maven's own errors, without its advice, or else
/// the last lines, as when it didn't start.
pub(super) fn what_went_wrong(output: &str) -> String {
    const ADVICE: &[&str] = &[
        "To see the full stack trace",
        "Re-run Maven",
        "For more information about the errors",
        "After correcting the problems",
        "[Help ",
    ];
    let said: Vec<_> = (output.lines())
        .filter_map(|line| line.strip_prefix("[ERROR]"))
        .map(|line| line.split("-> [Help").next().unwrap_or(line).trim())
        .filter(|line| !line.is_empty() && !ADVICE.iter().any(|advice| line.starts_with(advice)))
        .collect();
    if said.is_empty() {
        last_lines(output)
    } else {
        said.join("\n")
    }
}

impl WorktreeBuilds {
    /// Runs Maven as `call` says, or gives why not.
    pub(super) fn maven(&self, call: host::RunMaven, cancelled: Cancelled<'_>) -> Result<Built> {
        let maven = match self.find_maven(cancelled)? {
            Ok(maven) => maven,
            Err(needed) => return Ok(Err(BuildError::NoMaven(needed))),
        };
        let jdks = self.jdks();
        let version = version(&maven).context("its Maven isn't whole")?;
        let choose = |jdks: &[Found]| jdk::for_maven(&version, jdks, call.jdk.as_deref());
        if let Err(needed) = choose(&jdks) {
            return Ok(Err(BuildError::NoJdk(needed)));
        }
        let _lock = self.lock(&self.folders.build, cancelled)?;
        // Maven's own locks on its local repository work only among the threads of one Maven.
        let _repository = self.lock(&self.folders.maven, cancelled)?;
        let user = self.user_repository();
        let settings = settings(user.as_deref()).into_bytes();
        self.copy(call.files, vec![(SETTINGS.into(), settings)], cancelled)?;
        let command =
            |jdk: &Path, jdks: &[PathBuf]| self.maven_command(&maven, jdk, jdks, &call.args);
        self.run_on(jdks, choose, command, what_went_wrong, cancelled)
    }

    /// The copy of the Maven the worktree uses, made if it isn't there, or a sentence saying why
    /// there's none.
    pub(super) fn find_maven(&self, cancelled: Cancelled<'_>) -> Result<Result<PathBuf, String>> {
        // Not through a link, which could lead to a file of the user's.
        let wrapper = read_file_itself(&self.worktree.join(WRAPPER))
            .and_then(|text| Wrapper::parse(&String::from_utf8_lossy(&text)));
        let wanted = wrapper.as_ref().and_then(|wrapper| wrapper.version.clone());
        let installed = (self.places.mavens().into_iter())
            .filter_map(|home| Some((version(&home)?, home)))
            .find(|(version, _)| wrapper.is_none() || wanted.as_ref() == Some(version));
        let (from, source) = match (&installed, &wrapper) {
            (Some((version, home)), _) => (format!("{version} {}", home.display()), Ok(home)),
            // With its hash, so one downloaded by a branch that gives none isn't taken for it.
            (None, Some(wrapper)) => {
                let hash = wrapper.sha256.as_deref().unwrap_or_default();
                (format!("{} {hash}", wrapper.url), Err(wrapper))
            }
            (None, None) => return Ok(Err(NO_MAVEN.into())),
        };
        let folder = (self.folders.mavens).join(&install::hash(from.as_bytes())[..16]);
        let mut unavailable = None;
        let filled = install::once(
            &folder,
            &from,
            |folder| home_in(folder).is_some(),
            |whole, work| {
                match source {
                Ok(home) => copy_home(home, whole),
                Err(wrapper) => self.download_maven(wrapper, whole, work, cancelled).inspect_err(
                    |error| {
                        unavailable = Some(format!(
                            "The project uses {}, from {}, which Tarkka couldn't download: {error:#}.",
                            wrapper.name(),
                            wrapper.url
                        ));
                    },
                ),
            }
            },
        );
        if let Some(unavailable) = unavailable {
            return Ok(Err(unavailable));
        }
        filled.context("Couldn't set up Maven")?;
        Ok(Ok(home_in(&folder).context("its Maven isn't whole")?))
    }

    /// Downloads what `wrapper` names to `work`, and unpacks it in `whole`.
    fn download_maven(
        &self,
        wrapper: &Wrapper,
        whole: &Path,
        work: &Path,
        cancelled: Cancelled<'_>,
    ) -> Result<()> {
        let urls = [wrapper.url.clone()];
        let downloaded = self.downloads.download(&urls, MAX_FILE, cancelled).pop();
        let bytes = match downloaded.context("it wasn't downloaded")? {
            Ok(bytes) => bytes,
            Err(DownloadError::NotFound) => bail!("nothing is there, or it needs a password"),
            Err(DownloadError::Refused | DownloadError::NotAllowed) => {
                bail!("Tarkka downloads only from HTTPS addresses on the internet")
            }
            Err(DownloadError::TooLarge) => bail!("it's over {} MiB", MAX_FILE >> 20),
            Err(DownloadError::Failed(why)) => bail!(why),
        };
        if let Some(expected) = &wrapper.sha256
            && install::hash(&bytes) != *expected
        {
            bail!("it doesn't have the hash the project gives for it");
        }
        let archive = work.join("maven.zip");
        fs::write(&archive, bytes)?;
        archive::unpack(&archive, whole)
    }

    /// Runs the Maven in `maven` with the plugin's `args`, as its `mvn` script would.
    pub(super) fn maven_command(
        &self,
        maven: &Path,
        jdk: &Path,
        jdks: &[PathBuf],
        args: &[String],
    ) -> Result<sandbox::Command> {
        let (shared, project) = (&self.folders.maven, self.project());
        let mut read = vec![maven.to_path_buf()];
        read.extend(self.user_repository());
        let mut command = self.java(jdk, jdks, shared, &read, "");
        let property = |name: &str, path: &Path| format!("-D{name}={}", path.display());
        // Java reads it itself, in the sandbox, so what it says needn't be checked.
        let config = project.join(JVM_CONFIG);
        if config.is_file() {
            command.arg(format!("@{}", config.display()));
        }
        command
            .arg("-cp")
            .arg(classworlds(maven).context("its Maven isn't whole")?)
            .arg(property(
                "classworlds.conf",
                &maven.join("bin").join("m2.conf"),
            ))
            .arg(property("maven.home", maven))
            .arg(property(
                "library.jansi.path",
                &maven.join("lib").join("jansi-native"),
            ))
            // Where it finds the project's `.mvn`, even when the plugin gives it a pom elsewhere.
            .arg(property("maven.multiModuleProjectDirectory", &project))
            .arg("org.codehaus.plexus.classworlds.launcher.Launcher")
            .args(["--batch-mode", "-Dstyle.color=never", "--global-settings"])
            .arg(self.folders.build.join(SETTINGS))
            .arg(property("maven.repo.local", &shared.join("repository")))
            .args(self.args(args));
        Ok(command)
    }
}
