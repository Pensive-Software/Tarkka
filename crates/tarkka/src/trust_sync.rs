//! Keeps the repositories the projects trust in step with `trusted.toml`: read when the file
//! changes, and saved when the user trusts a repository or stops trusting one.

use gpui::{App, Entity};
use model::{ConfigEvent, ConfigFiles, Projects, ProjectsEvent, TrustedRepositories};

use crate::config_sync::warn;

pub fn init(files: Entity<ConfigFiles>, projects: Entity<Projects>, cx: &mut App) {
    cx.subscribe(&files, {
        let projects = projects.clone();
        move |files, event, cx| {
            if let ConfigEvent::TrustedRead = event {
                load(&files, &projects, cx);
            }
        }
    })
    .detach();
    cx.subscribe(&projects, move |projects, event, cx| {
        if let ProjectsEvent::TrustChanged = event {
            let Some(text) = projects
                .read(cx)
                .trusted_repositories()
                .map(TrustedRepositories::to_text)
            else {
                return;
            };
            files.update(cx, |files, cx| files.save_trusted(text, cx));
        }
    })
    .detach();
}

/// A file that doesn't parse trusts nothing, so a typo can't leave a server running.
fn load(files: &Entity<ConfigFiles>, projects: &Entity<Projects>, cx: &mut App) {
    let text = files.read(cx).trusted.clone().unwrap_or_default();
    let trusted = TrustedRepositories::parse(&text).unwrap_or_else(|error| {
        warn("Couldn't read trusted.toml", [error.to_string()], cx);
        TrustedRepositories::default()
    });
    // The settings files were read just before, but the settings observer that passes their
    // choice of servers on runs later, after trust has started servers.
    ui::apply_language_servers(projects, cx);
    ui::start_plugins(cx);
    projects.update(cx, |projects, cx| {
        projects.set_trusted_repositories(trusted, cx)
    });
}

#[cfg(test)]
mod tests;
