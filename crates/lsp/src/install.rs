//! The servers Tarkka runs, which it installs itself: pinned releases, verified by
//! checksum, unpacked into a cache shared by every project and every running Tarkka, and
//! published whole or not at all. No package manager, Node or toolchain is needed.

use std::{
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result, anyhow, bail};
use plugin::install::{copy_limited, once};
use sha2::{Digest, Sha256, Sha512};

use crate::servers::{ServerCommand, ServerKind};

const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;
const MAX_UNPACKED: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug)]
struct Release {
    server: String,
    target: String,
    version: String,
    url: String,
    checksum: String,
    archive: String,
    executable: String,
}

impl Release {
    fn for_target(kind: ServerKind, target: &str) -> Result<Self> {
        let releases: serde_json::Value = serde_json::from_str(include_str!("releases.json"))?;
        let release = releases
            .as_array()
            .into_iter()
            .flatten()
            .find(|release| release["server"] == kind.program() && release["target"] == target)
            .ok_or_else(|| anyhow!("Tarkka has no {} release for {target}", kind.program()))?;
        let field = |name: &str| {
            release[name]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| anyhow!("the {} release has no {name}", kind.program()))
        };
        Ok(Self {
            server: field("server")?,
            target: field("target")?,
            version: field("version")?,
            url: field("url")?,
            checksum: field("checksum")?,
            archive: field("archive")?,
            executable: field("executable")?,
        })
    }

    /// Whether `directory` has the files it needs to run.
    fn is_whole(&self, directory: &Path) -> bool {
        directory.join(&self.executable).is_file()
            && (self.server != "tsgo" || directory.join("lib/lib.d.ts").is_file())
    }
}

/// The version of `kind` Tarkka installs, if it has one for this machine.
pub(crate) fn version(kind: ServerKind) -> Option<String> {
    Some(Release::for_target(kind, target().ok()?).ok()?.version)
}

pub(crate) struct Installs {
    directory: PathBuf,
}

impl Installs {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    pub fn install_for(&self, kind: ServerKind) -> Result<ServerCommand> {
        let release = Release::for_target(kind, target()?)?;
        self.install(kind, &release, download)
    }

    fn install(
        &self,
        kind: ServerKind,
        release: &Release,
        fetch: impl FnOnce(&str, &Path) -> Result<()>,
    ) -> Result<ServerCommand> {
        if !self.directory.is_absolute() {
            bail!("the language server cache must be an absolute path");
        }
        let destination = self
            .directory
            .join(&release.server)
            .join(&release.version)
            .join(&release.target);
        once(
            &destination,
            &release.checksum,
            |folder| release.is_whole(folder),
            |folder, work| {
                let archive = work.join("download");
                fetch(&release.url, &archive)
                    .with_context(|| format!("Couldn't download {}", release.url))?;
                verify(&archive, &release.checksum)?;
                extract(release, &archive, folder)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let executable = folder.join(&release.executable);
                    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))?;
                }
                Ok(())
            },
        )?;
        Ok(kind.command(destination, &release.executable))
    }
}

fn target() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => Ok("aarch64-pc-windows-msvc"),
        ("macos", "x86_64") => Ok("x86_64-apple-darwin"),
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        ("linux", "x86_64") if !cfg!(target_env = "musl") => Ok("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") if !cfg!(target_env = "musl") => Ok("aarch64-unknown-linux-gnu"),
        (os, arch) => bail!("Tarkka can't install language servers on {os}/{arch}"),
    }
}

fn download(url: &str, destination: &Path) -> Result<()> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", "Tarkka-language-servers")
        .call()?;
    let mut file = File::create(destination)?;
    copy_limited(response.body_mut().as_reader(), &mut file, MAX_DOWNLOAD)?;
    file.sync_all()?;
    Ok(())
}

fn verify(archive: &Path, expected: &str) -> Result<()> {
    let (algorithm, expected) = expected
        .split_once(':')
        .ok_or_else(|| anyhow!("the release's checksum has no algorithm"))?;
    let mut file = File::open(archive)?;
    let actual = match algorithm {
        "sha256" => {
            let mut hash = Sha256::new();
            io::copy(&mut file, &mut hash)?;
            format!("{:x}", hash.finalize())
        }
        "sha512" => {
            let mut hash = Sha512::new();
            io::copy(&mut file, &mut hash)?;
            format!("{:x}", hash.finalize())
        }
        _ => bail!("the release's checksum uses {algorithm}, which Tarkka can't check"),
    };
    if actual != expected {
        bail!("the download's checksum doesn't match the release's");
    }
    Ok(())
}

fn extract(release: &Release, archive: &Path, destination: &Path) -> Result<()> {
    match release.archive.as_str() {
        "gz" => {
            copy_limited(
                flate2::read::GzDecoder::new(File::open(archive)?),
                &mut File::create(destination.join(&release.executable))?,
                MAX_UNPACKED,
            )?;
        }
        "zip" => {
            let mut zip = zip::ZipArchive::new(File::open(archive)?)?;
            let entry = zip.by_name(&release.executable)?;
            copy_limited(
                entry,
                &mut File::create(destination.join(&release.executable))?,
                MAX_UNPACKED,
            )?;
        }
        // An npm package.
        "tgz" => {
            let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(File::open(archive)?));
            let mut remaining = MAX_UNPACKED;
            for entry in archive.entries()? {
                let mut entry = entry?;
                let path = entry.path()?;
                let relative = path
                    .strip_prefix("package")
                    .map_err(|_| anyhow!("the archive has a file outside its package"))?;
                if relative
                    .components()
                    .any(|component| !matches!(component, Component::Normal(_)))
                {
                    bail!("the archive has a path that leaves its folder");
                }
                let output = destination.join(relative);
                let kind = entry.header().entry_type();
                if kind.is_dir() {
                    fs::create_dir_all(output)?;
                } else if kind.is_file() {
                    if let Some(parent) = output.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    remaining -= copy_limited(&mut entry, &mut File::create(output)?, remaining)?;
                } else {
                    bail!("the archive has a link or special file");
                }
            }
        }
        other => bail!("Tarkka can't unpack a {other} archive"),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
