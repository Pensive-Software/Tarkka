//! The Languages category in Settings, which chooses a server for each group of languages, and the
//! server's own options.
//!
//! The settings are made from the servers the backend offers, once, before the settings file loads,
//! so they live as long as the app.

use std::collections::HashMap;

use gpui::{App, Entity, Global};
use model::{Projects, ServerChoices, ServerOption, ServerProvider};
use settings::{
    AnySetting, Category, Choice, Choices, Control, Page, Scope, Setting, Settings, ShownWhen,
};

pub(crate) static CATEGORY: Category = Category::new(
    "Languages",
    "Language servers, and the settings each one has",
);

struct LanguageSettings {
    groups: Vec<GroupSettings>,
    options: Vec<OptionSetting>,
}

impl Global for LanguageSettings {}

struct GroupSettings {
    id: String,
    /// Whether a server analyzes the group.
    on: &'static Setting<bool>,
    /// `None` when the group has only one server.
    server: Option<&'static Setting<String>>,
}

struct OptionSetting {
    provider: String,
    key: String,
    setting: &'static Setting<String>,
}

/// Lists a page for each group of languages. Declaring them again, as a mock does in a running app,
/// keeps the ones already made.
pub fn declare_settings(providers: &[ServerProvider], cx: &mut App) {
    if cx.has_global::<LanguageSettings>() {
        return;
    }
    let mut groups: Vec<Vec<&ServerProvider>> = Vec::new();
    for provider in providers {
        match groups
            .iter_mut()
            .find(|servers| servers[0].group.id == provider.group.id)
        {
            Some(servers) => servers.push(provider),
            None => groups.push(vec![provider]),
        }
    }
    let mut made = LanguageSettings {
        groups: Vec::new(),
        options: Vec::new(),
    };
    for servers in groups {
        let group = &servers[0].group;
        let page = Page::new(&CATEGORY, leak(group.name.clone()));
        let on = forever(Setting {
            key: leak(format!("languages.{}.language_server", group.id)),
            name: "Language server",
            description: leak(format!(
                "Diagnostics, hints, hovers and go to definition in {} files",
                group.name
            )),
            default: true,
            control: Control::Switch(|_, _| {
                [
                    Choice::new(false, "Off").note(
                        "These files keep their syntax colors, without diagnostics, hints or go \
                         to definition",
                    ),
                    Choice::new(true, "On"),
                ]
            }),
        });
        let mut listed: Vec<&'static dyn AnySetting> = vec![on];
        let server = (servers.len() > 1).then(|| {
            let choices = servers.iter();
            let choices = choices.map(|server| (server.id.clone(), server.label.clone()));
            let server = forever(Setting {
                key: leak(format!("languages.{}.server", group.id)),
                name: "Server",
                description: leak(format!(
                    "Which language server analyzes {} files",
                    group.name
                )),
                default: servers[0].id.clone(),
                control: Control::Select(listing(choices)),
            });
            listed.push(forever(ShownWhen {
                setting: server,
                when: Box::new(move |scope, cx| on.get_in(scope, cx)),
            }));
            server
        });
        Settings::declare(page, listed, cx);
        for provider in servers.iter().filter(|server| !server.options.is_empty()) {
            let card = page.card(leak(format!("{} settings", provider.label)));
            let mut listed: Vec<&'static dyn AnySetting> = Vec::new();
            for option in &provider.options {
                let setting = option_setting(provider, option);
                made.options.push(OptionSetting {
                    provider: provider.id.clone(),
                    key: option.key.clone(),
                    setting,
                });
                let chosen = provider.id.clone();
                listed.push(forever(ShownWhen {
                    setting,
                    when: Box::new(move |scope, cx| {
                        on.get_in(scope, cx)
                            && server.is_none_or(|server| server.get_in(scope, cx) == chosen)
                    }),
                }));
            }
            Settings::declare(card, listed, cx);
        }
        made.groups.push(GroupSettings {
            id: group.id.clone(),
            on,
            server,
        });
    }
    cx.set_global(made);
}

/// Shows two to four choices side by side, or more in a select.
fn option_setting(provider: &ServerProvider, option: &ServerOption) -> &'static Setting<String> {
    let choices = listing(option.choices.iter().cloned());
    forever(Setting {
        key: leak(format!("language_servers.{}.{}", provider.id, option.key)),
        name: leak(option.name.clone()),
        description: leak(option.description.clone()),
        default: option.default_value().to_owned(),
        control: match option.choices.len() {
            2..=4 => Control::Segmented(choices),
            _ => Control::Select(choices),
        },
    })
}

impl LanguageSettings {
    fn choices(&self, scope: Scope, cx: &App) -> ServerChoices {
        let mut servers = HashMap::new();
        for group in &self.groups {
            if !group.on.get_in(scope, cx) {
                servers.insert(group.id.clone(), None);
            } else if let Some(server) = group.server {
                servers.insert(group.id.clone(), Some(server.get_in(scope, cx)));
            }
        }
        let mut options: HashMap<String, model::ServerOptions> = HashMap::new();
        for option in &self.options {
            options
                .entry(option.provider.clone())
                .or_default()
                .insert(option.key.clone(), option.setting.get_in(scope, cx));
        }
        ServerChoices { servers, options }
    }
}

/// Applies the settings now, and whenever they change.
pub fn follow_language_servers(projects: Entity<Projects>, cx: &mut App) {
    apply(&projects, cx);
    let following = projects.clone();
    cx.observe_global::<Settings>(move |cx| apply(&following, cx))
        .detach();
    // A project opened since has no choices yet.
    cx.observe(&projects, |projects, cx| apply(&projects, cx))
        .detach();
}

/// Applies the settings once, as [`follow_language_servers`] does whenever they change. Call it
/// where servers might start before that hears of settings just loaded.
pub fn apply(projects: &Entity<Projects>, cx: &mut App) {
    let Some(made) = cx.try_global::<LanguageSettings>() else {
        return;
    };
    let chosen: Vec<_> = projects
        .read(cx)
        .projects
        .iter()
        .map(|project| (project.id, made.choices(Scope::Project(project.id.0), cx)))
        .collect();
    projects.update(cx, |projects, cx| projects.set_server_choices(chosen, cx));
}

/// Lists `choices`, each a value and its label.
fn listing(choices: impl Iterator<Item = (String, String)>) -> Choices<String> {
    let choices: Vec<_> = choices
        .map(|(value, label)| Choice::new(value, label))
        .collect();
    forever(move |_: Scope, _: &App| choices.clone())
}

/// A setting made at runtime needs its name for as long as the app runs.
fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// [`Settings::declare`] needs a setting for as long as the app runs.
fn forever<T>(setting: T) -> &'static T {
    Box::leak(Box::new(setting))
}

/// Gives tests what a project would read.
#[cfg(test)]
fn choices_in(scope: Scope, cx: &App) -> ServerChoices {
    cx.global::<LanguageSettings>().choices(scope, cx)
}

#[cfg(test)]
mod tests;
