//! The backends for Tarkka's folders on disk: the config folder, and the state folder with the
//! list of projects opened and the saved reviews.

mod recent;
mod reviews;

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::Result;
use disk::{link_target, replace_file, toml_files};
use etcetera::BaseStrategy;
use model::{ConfigBackend, TomlFile};
use notify::{RecursiveMode, Watcher};
pub use recent::RecentFile;
pub use reviews::ReviewsFolder;

/// Tarkka's folder in each of the user's folders, such as `~/.config/tarkka`.
const FOLDER: &str = if cfg!(windows) { "Tarkka" } else { "tarkka" };

/// `~/.local/state/tarkka` on Linux and macOS, and `%APPDATA%\Tarkka` on Windows, which has no
/// state folder. `None` when there's no home folder.
fn state_folder() -> Option<PathBuf> {
    let base = etcetera::choose_base_strategy().ok()?;
    let folder = base.state_dir().unwrap_or_else(|| base.data_dir());
    Some(folder.join(FOLDER))
}

#[derive(Debug)]
pub struct ConfigFolder {
    dir: PathBuf,
}

impl ConfigFolder {
    /// `~/.config/tarkka` on Linux and macOS, `%APPDATA%\Tarkka` on Windows. `None` when
    /// there's no home folder.
    pub fn find() -> Option<Self> {
        let base = etcetera::choose_base_strategy().ok()?;
        Some(Self::new(base.config_dir().join(FOLDER)))
    }

    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.toml")
    }

    fn trusted_path(&self) -> PathBuf {
        self.dir.join("trusted.toml")
    }

    fn themes_dir(&self) -> PathBuf {
        self.dir.join("themes")
    }

    fn projects_dir(&self) -> PathBuf {
        self.dir.join("projects")
    }
}

fn read_or_empty(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => Ok(result?),
    }
}

impl ConfigBackend for ConfigFolder {
    fn read_settings(&self) -> Result<String> {
        read_or_empty(&self.settings_path())
    }

    fn write_settings(&self, text: &str) -> Result<()> {
        replace_file(&self.settings_path(), text)
    }

    /// A symlinked `settings.toml` stays the path opened, and a dangling one gets its target.
    fn settings_file(&self) -> Result<Option<PathBuf>> {
        let file = self.settings_path();
        let target = link_target(&file);
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)?;
        }
        let created = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target);
        match created {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            created => drop(created?),
        }
        Ok(Some(file))
    }

    fn read_trusted(&self) -> Result<String> {
        read_or_empty(&self.trusted_path())
    }

    fn write_trusted(&self, text: &str) -> Result<()> {
        replace_file(&self.trusted_path(), text)
    }

    fn read_themes(&self) -> Result<Vec<TomlFile>> {
        toml_files(&self.themes_dir())
    }

    fn read_projects(&self) -> Result<Vec<TomlFile>> {
        toml_files(&self.projects_dir())
    }

    fn write_project(&self, name: &str, text: &str) -> Result<()> {
        replace_file(&self.projects_dir().join(format!("{name}.toml")), text)
    }

    fn themes_folder(&self) -> Option<PathBuf> {
        Some(self.themes_dir())
    }

    /// Creates the file only if it doesn't exist, so nothing is ever replaced.
    fn write_theme(&self, name: &str, text: &str) -> Result<()> {
        let folder = self.themes_dir();
        fs::create_dir_all(&folder)?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(folder.join(format!("{name}.toml")))?;
        file.write_all(text.as_bytes())?;
        Ok(())
    }

    /// Watches the folder, the themes in it, and the real folder of a symlinked `settings.toml`.
    /// Editors often save by replacing the file, so this watches folders rather than files. A
    /// folder that doesn't exist yet isn't watched until the next launch.
    fn watch(&self, changed: Box<dyn Fn() + Send + Sync>) -> Result<Box<dyn Send>> {
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.is_ok_and(|event| !event.kind.is_access()) {
                    changed();
                }
            })?;
        let linked = link_target(&self.settings_path())
            .parent()
            .map(Path::to_path_buf)
            .filter(|linked| *linked != self.dir);
        let folders = [self.dir.clone(), self.themes_dir(), self.projects_dir()];
        for folder in folders
            .into_iter()
            .chain(linked)
            .filter(|folder| folder.is_dir())
        {
            watcher.watch(&folder, RecursiveMode::NonRecursive)?;
        }
        Ok(Box::new(watcher))
    }
}

#[cfg(test)]
mod tests;
