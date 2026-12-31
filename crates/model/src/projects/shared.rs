//! What a repository shares for everyone who opens it: the themes and run configurations in its
//! `.tarkka` folder, and the scripts in its `package.json`.

use std::path::Path;

use anyhow::{Result, anyhow, bail};
use gpui::{Context, Task};

use super::{ProjectId, Projects, ProjectsEvent, writes::Touches};
use crate::{
    Notice, Notices, Origin, PACKAGE_FILE, PROJECT_FILE, PackageFile, ProjectFile, Rename,
    RunConfig, TomlFile, Version,
};

/// Where a repository shares its themes, which only apply in that project.
pub const PROJECT_THEMES: &str = ".tarkka/themes";

impl Projects {
    pub fn themes(&self, project: ProjectId) -> Option<&[TomlFile]> {
        self.project_state(project)?.themes.as_deref()
    }

    pub fn read_themes(&mut self, project: ProjectId, cx: &mut Context<Self>) -> Task<Result<()>> {
        let Some(root) = self.project(project).map(|it| it.repository.root.clone()) else {
            return Task::ready(Ok(()));
        };
        let read = self.git.call(
            format!("Couldn't read {PROJECT_THEMES}"),
            move |git| git.toml_files(&root, Path::new(PROJECT_THEMES)),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let themes = read.await?;
            this.update(cx, |this, cx| {
                if this.themes(project) != Some(themes.as_slice()) {
                    this.project_state_mut(project).themes = Some(themes);
                    cx.emit(ProjectsEvent::ThemesRead(project));
                }
            })
        })
    }

    /// Adds a theme file called `name` to the ones `project` shares, then reads them again. Fails,
    /// leaving the file alone, when one by that name exists.
    pub fn add_theme(
        &mut self,
        project: ProjectId,
        name: String,
        text: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(root) = self.project(project).map(|it| it.repository.root.clone()) else {
            return Task::ready(Err(anyhow!("the project isn't open")));
        };
        let path = Path::new(PROJECT_THEMES).join(format!("{name}.toml"));
        let worktree = root.clone();
        let written = self.git.call(
            "Couldn't save the theme",
            move |git| {
                if git.read_file(&worktree, &path)? != Version::Missing {
                    bail!("{} already exists", path.display());
                }
                git.write_file(&worktree, &path, text.as_bytes())
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            written.await?;
            let themes = this.update(cx, |this, cx| {
                this.read_after(root, Touches::Files, cx).detach();
                this.read_themes(project, cx)
            })?;
            themes.await
        })
    }

    pub fn run_configs(&self, project: ProjectId) -> &[RunConfig] {
        self.project_state(project)
            .map_or(&[], |state| state.run_configs.as_slice())
    }

    pub fn package_file(&self, project: ProjectId) -> &PackageFile {
        const NONE: &PackageFile = &PackageFile::Missing;
        self.project_state(project)
            .map_or(NONE, |state| &state.package_file)
    }

    /// Reads what the project offers to run: its run configurations and its scripts. Each failure
    /// is reported.
    pub fn read_runnable(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        self.read_run_configs(project, cx).detach();
        self.read_package_file(project, cx).detach();
    }

    fn read_package_file(
        &mut self,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(root) = self.project(project).map(|it| it.repository.root.clone()) else {
            return Task::ready(Ok(()));
        };
        let read = self.git.call(
            format!("Couldn't read {PACKAGE_FILE}"),
            move |git| PackageFile::read_in(git, &root),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let package = read.await?;
            this.update(cx, |this, cx| {
                if *this.package_file(project) != package {
                    this.project_state_mut(project).package_file = package;
                    cx.notify();
                }
            })
        })
    }

    /// Reads the run configurations in the project's `.tarkka/project.toml`. A project without the
    /// file has none, and a file that doesn't parse posts a notice and leaves them as they were.
    pub fn read_run_configs(
        &mut self,
        project: ProjectId,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(root) = self.project(project).map(|it| it.repository.root.clone()) else {
            return Task::ready(Ok(()));
        };
        let title = format!("Couldn't read {PROJECT_FILE}");
        let read = self.git.call(
            title.clone(),
            move |git| git.read_file(&root, Path::new(PROJECT_FILE)),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let file = read.await?;
            let changed = this.update(cx, |this, _| {
                let last = &mut this.project_state_mut(project).project_file;
                let changed = last.as_ref() != Some(&file);
                *last = Some(file.clone());
                changed
            })?;
            if !changed {
                return Ok(());
            }
            let configs = match file {
                Version::Text(text) => ProjectFile::parse(&text).inspect_err(|error| {
                    let notice = Notice::failed(title, Origin::Config, error);
                    cx.update(|cx| Notices::post(notice, cx));
                })?,
                Version::Missing | Version::Binary(_) => ProjectFile::default(),
            }
            .run;
            this.update(cx, |this, cx| {
                this.insert_run_configs(project, configs);
                cx.notify();
            })
        })
    }

    /// Makes `configs` the run configurations `project`'s file shares, then reads them again. The
    /// rest of the file stays as it was, and a configuration `renamed` keeps its table. Fails,
    /// changing nothing, in a repository that isn't trusted or while the file doesn't parse.
    pub fn set_run_configs(
        &mut self,
        project: ProjectId,
        configs: Vec<RunConfig>,
        renamed: Option<Rename>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(root) = self.project(project).map(|it| it.repository.root.clone()) else {
            return Task::ready(Err(anyhow!("the project isn't open")));
        };
        let written = self.call_git(
            &root,
            format!("Couldn't save {PROJECT_FILE}"),
            move |git, root, trust| {
                trust.allow_write()?;
                let path = Path::new(PROJECT_FILE);
                let text = match git.read_file(root, path)? {
                    Version::Text(text) => text,
                    Version::Missing => String::new(),
                    Version::Binary(_) => bail!("{PROJECT_FILE} isn't text"),
                };
                git.write_file(
                    root,
                    path,
                    ProjectFile::with_run(&text, &configs, renamed.as_ref())?.as_bytes(),
                )
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            written.await?;
            let read = this.update(cx, |this, cx| {
                this.read_after(root, Touches::Files, cx).detach();
                this.read_run_configs(project, cx)
            })?;
            read.await
        })
    }

    /// Shows `package` as what `project`'s package.json was read as.
    #[cfg(any(test, feature = "fixtures"))]
    pub(crate) fn insert_package_file(&mut self, project: ProjectId, package: PackageFile) {
        self.project_state_mut(project).package_file = package;
    }

    pub(crate) fn insert_run_configs(&mut self, project: ProjectId, configs: Vec<RunConfig>) {
        self.project_state_mut(project).run_configs = configs;
    }
}

#[cfg(test)]
mod tests;
