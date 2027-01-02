//! Plugins, and the Plugins category in Settings, which has a page for each. rust-analyzer and
//! tsgo are part of Tarkka, and are listed as plugins too.
//!
//! Plugins come and go while Tarkka runs. Once the settings files are read, this has the backend
//! find the plugins, then again whenever one is installed, replaced or removed, or a setting
//! changes which are wanted. Each time, it makes the pages again and has the projects start and
//! stop servers. Finding them reads the disk, so that's done off the main thread.

mod pages;
mod pull_requests;

use std::{sync::Arc, time::Duration};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{App, BorrowAppContext as _, Entity, Global, Task};
use model::{
    FoldersOff, LanguageServerBackend, Notice, Notices, Origin, PluginChoices, PluginSource,
    PluginSummary, Projects, ServerProvider, Severity, Trusted,
};
use pages::Pages;
use settings::{Category, Scope, Settings};

pub(crate) static CATEGORY: Category =
    Category::new("Plugins", "Language servers and other additions to Tarkka");

/// What earlier versions called the switches for Tarkka's own servers.
const RENAMED: [(&str, &str); 2] = [
    (
        "languages.rust.language_server",
        "plugins.rust-analyzer.enabled",
    ),
    (
        "languages.typescript.language_server",
        "plugins.tsgo.enabled",
    ),
];

/// How long after a download failed to try again, which doubles each time up to the longest.
const RETRY: Duration = Duration::from_secs(30);
const LONGEST_RETRY: Duration = Duration::from_secs(30 * 60);

struct Plugins {
    backend: Arc<dyn LanguageServerBackend>,
    projects: Option<Entity<Projects>>,
    pages: Pages,
    /// Whether the settings files were read, before which nothing is looked for or lent.
    started: bool,
    /// Which kinds of folder the backend was last told are off.
    told: Option<FoldersOff>,
    /// Which plugins the backend was last told are trusted.
    told_trusted: Option<Trusted>,
    /// What the plugins were last found with.
    found_with: PluginChoices,
    finding: bool,
    /// Whether something changed since the search going on began.
    find_again: bool,
    downloading: bool,
    /// Tries a download that failed again, and how long the next waits.
    retry: Option<Task<()>>,
    retry_after: Duration,
    /// What finding and downloading them last said, which isn't said again while it stays the
    /// same.
    said: Vec<Notice>,
    said_downloading: Vec<Notice>,
    _watch: Option<Box<dyn Send>>,
}

impl Global for Plugins {}

/// Lists a page for each plugin `backend` has. Declaring them again, as a mock does in a running
/// app, keeps the ones already made.
pub fn declare_settings(backend: Arc<dyn LanguageServerBackend>, cx: &mut App) {
    if cx.has_global::<Plugins>() {
        return;
    }
    // Plugins that aren't installed now, or found yet, have settings here.
    Settings::declare_open_table("plugins", cx);
    Settings::declare_open_table("languages", cx);
    for (old, new) in RENAMED {
        Settings::declare_renamed(old, new, cx);
    }
    pull_requests::declare_settings(cx);
    let pages = Pages::new(backend.plugins(), backend.providers());
    pages.declare(cx);
    cx.set_global(Plugins {
        backend,
        projects: None,
        pages,
        started: false,
        told: None,
        told_trusted: None,
        found_with: PluginChoices::default(),
        finding: false,
        find_again: false,
        downloading: false,
        retry: None,
        retry_after: RETRY,
        said: Vec::new(),
        said_downloading: Vec::new(),
        _watch: None,
    });
}

/// Finds the plugins installed, and keeps following them. Call it once the settings files are
/// read, as they say which to run and what those may read. Only the first call does anything.
pub fn start_plugins(cx: &mut App) {
    if !cx.has_global::<Plugins>() || cx.global::<Plugins>().started {
        return;
    }
    cx.global_mut::<Plugins>().started = true;
    apply_everywhere(cx);
    cx.observe_global::<Settings>(apply_everywhere).detach();
    refresh_plugins(cx);

    let backend = cx.global::<Plugins>().backend.clone();
    let (changed, mut changes) = mpsc::unbounded();
    let watching = cx.background_executor().spawn(async move {
        backend.watch_plugins(Box::new(move || {
            changed.unbounded_send(()).ok();
        }))
    });
    cx.spawn(async move |cx| {
        let watch = match watching.await {
            Ok(watch) => watch,
            Err(error) => {
                let title = "Tarkka won't notice plugins that change until it starts again";
                let notice = Notice::failed(title, Origin::Language, &error);
                cx.update(|cx| Notices::post(notice, cx));
                return;
            }
        };
        cx.update(|cx| {
            cx.global_mut::<Plugins>()._watch = Some(watch);
            // One could have been installed since they were found.
            refresh_plugins(cx);
        });
        while changes.next().await.is_some() {
            cx.update(refresh_plugins);
        }
    })
    .detach();
}

/// Tells the backend which kinds of folder are off and which plugins are trusted, and finds the
/// plugins again when others are wanted.
fn apply_everywhere(cx: &mut App) {
    let plugins = cx.global::<Plugins>();
    let off = plugins.pages.folders_off(cx);
    let trusted = plugins.pages.trusted(cx);
    let wanted = plugins.pages.plugin_choices(cx);
    if plugins.told.as_ref() != Some(&off) {
        plugins.backend.set_plugin_folders_off(off.clone());
        cx.global_mut::<Plugins>().told = Some(off);
    }
    let plugins = cx.global_mut::<Plugins>();
    if plugins.told_trusted.as_ref() != Some(&trusted) {
        plugins.backend.set_plugin_trusted(trusted.clone());
        plugins.told_trusted = Some(trusted);
    }
    if cx.global::<Plugins>().found_with != wanted {
        refresh_plugins(cx);
    }
}

/// Finds the plugins again, as when the folder they're kept in changed. It does nothing before
/// [`start_plugins`].
pub fn refresh_plugins(cx: &mut App) {
    if !cx.has_global::<Plugins>() || !cx.global::<Plugins>().started {
        return;
    }
    let choices = cx.global::<Plugins>().pages.plugin_choices(cx);
    let plugins = cx.global_mut::<Plugins>();
    if plugins.finding {
        plugins.find_again = true;
        return;
    }
    plugins.finding = true;
    plugins.found_with = choices.clone();
    let backend = plugins.backend.clone();
    let finding = cx.background_executor().spawn(async move {
        let notices = backend.refresh_plugins(&choices);
        (backend.plugins(), backend.providers(), notices)
    });
    cx.spawn(async move |cx| {
        let (plugins, providers, notices) = finding.await;
        cx.update(|cx| found(plugins, providers, notices, cx));
    })
    .detach();
}

fn found(
    summaries: Vec<PluginSummary>,
    providers: Vec<ServerProvider>,
    notices: Vec<Notice>,
    cx: &mut App,
) {
    let plugins = cx.global_mut::<Plugins>();
    plugins.finding = false;
    let find_again = std::mem::take(&mut plugins.find_again);
    let mut news = unsaid(&mut plugins.said, notices);
    let changed = !plugins.pages.are_for(&summaries, &providers);
    if changed {
        plugins.pages = Pages::new(summaries, providers.clone());
        let problems = cx.update_global::<Plugins, _>(|plugins, cx| plugins.pages.declare(cx));
        news.extend(problems.into_iter().map(|problem| Notice {
            severity: Severity::Warning,
            origin: Origin::Config,
            title: "Setting ignored".into(),
            detail: Some(problem.into()),
        }));
        if let Some(projects) = cx.global::<Plugins>().projects.clone() {
            let chosen = server_choices(&projects, cx);
            projects.update(cx, |projects, cx| {
                projects.refresh_language_servers(providers, chosen, cx)
            });
        }
    }
    for notice in news {
        Notices::post(notice, cx);
    }
    let plugins = cx.global::<Plugins>();
    if find_again || plugins.found_with != plugins.pages.plugin_choices(cx) {
        refresh_plugins(cx);
    } else {
        download(cx);
    }
}

/// Those of `notices` that weren't `said` the last time, which they replace.
fn unsaid(said: &mut Vec<Notice>, notices: Vec<Notice>) -> Vec<Notice> {
    let before = std::mem::replace(said, notices);
    (said.iter())
        .filter(|notice| !before.contains(notice))
        .cloned()
        .collect()
}

/// Downloads the plugins that come with Tarkka and aren't here yet, then finds them. It tries
/// again later when one fails, as while there's no network.
fn download(cx: &mut App) {
    let plugins = cx.global_mut::<Plugins>();
    let mut sources = plugins.pages.sources();
    if plugins.downloading || !sources.any(|source| source == PluginSource::Bundled) {
        return;
    }
    drop(sources);
    plugins.downloading = true;
    plugins.retry = None;
    let (backend, choices) = (plugins.backend.clone(), plugins.found_with.clone());
    let downloading = cx.background_executor().spawn({
        let choices = choices.clone();
        async move { backend.fetch_plugins(&choices) }
    });
    cx.spawn(async move |cx| {
        let (any, notices) = downloading.await;
        cx.update(|cx| {
            let plugins = cx.global_mut::<Plugins>();
            plugins.downloading = false;
            let wants_others = plugins.found_with != choices;
            if notices.is_empty() {
                plugins.retry_after = RETRY;
            } else {
                let after = plugins.retry_after;
                plugins.retry_after = (after * 2).min(LONGEST_RETRY);
                let retry = cx.spawn(async move |cx| {
                    cx.background_executor().timer(after).await;
                    cx.update(download);
                });
                cx.global_mut::<Plugins>().retry = Some(retry);
            }
            let plugins = cx.global_mut::<Plugins>();
            for notice in unsaid(&mut plugins.said_downloading, notices) {
                Notices::post(notice, cx);
            }
            if any || wants_others {
                refresh_plugins(cx);
            }
        });
    })
    .detach();
}

/// Has `projects` run the servers the settings choose, now and whenever they change.
pub fn follow_language_servers(projects: Entity<Projects>, cx: &mut App) {
    if !cx.has_global::<Plugins>() {
        return;
    }
    cx.global_mut::<Plugins>().projects = Some(projects.clone());
    apply(&projects, cx);
    let following = projects.clone();
    cx.observe_global::<Settings>(move |cx| apply(&following, cx))
        .detach();
    // A project opened since has no choices yet.
    cx.observe(&projects, |projects, cx| apply(&projects, cx))
        .detach();
}

/// Applies the choice of servers once, as [`follow_language_servers`] does whenever it changes.
/// Call it where servers might start before that hears of settings just loaded.
pub fn apply(projects: &Entity<Projects>, cx: &mut App) {
    if !cx.has_global::<Plugins>() {
        return;
    }
    let chosen = server_choices(projects, cx);
    projects.update(cx, |projects, cx| projects.set_server_choices(chosen, cx));
}

fn server_choices(
    projects: &Entity<Projects>,
    cx: &App,
) -> Vec<(model::ProjectId, model::ServerChoices)> {
    let pages = &cx.global::<Plugins>().pages;
    let projects = projects.read(cx).projects.iter();
    projects
        .map(|project| project.id)
        .map(|id| (id, pages.server_choices(Scope::Project(id), cx)))
        .collect()
}

#[cfg(any(test, feature = "mocks"))]
mod sample;
#[cfg(any(test, feature = "mocks"))]
pub(crate) use sample::SamplePlugins;

#[cfg(test)]
mod tests;
