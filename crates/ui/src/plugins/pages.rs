//! A page of settings for each plugin: whether it runs, its servers' options, which folders
//! outside the project it may read, and whether it's trusted with the permissions it asks for. When plugins have servers for the same languages, one more
//! page chooses between them.
//!
//! Trusting a plugin trusts the build of it installed, by its fingerprint, so an update, or
//! another plugin installed with its ID, isn't trusted until the user says so again.
//!
//! The settings store keeps a setting for as long as the app runs, so each time the plugins change
//! their settings are leaked. That's a few kilobytes, and only when one was really changed.

use std::collections::{BTreeSet, HashMap};

use gpui::App;
use model::{
    FoldersOff, FoundFolder, OptionKind, OptionValue, PluginChoices, PluginFolder, PluginSource,
    PluginSummary, ServerChoices, ServerOption, ServerProvider, Trusted,
};
use settings::{
    AnySetting, Choice, Choices, Control, Page, Scope, Scopes, Setting, Settings, ShownWhen,
};

use super::CATEGORY;

/// What each setting of a card needs to be listed.
type Card = (Page, Scopes, Vec<&'static dyn AnySetting>);

/// The settings made for some plugins and their servers.
pub(super) struct Pages {
    summaries: Vec<PluginSummary>,
    providers: Vec<ServerProvider>,
    plugins: Vec<PluginPage>,
    groups: Vec<Group>,
    cards: Vec<Card>,
}

struct PluginPage {
    id: String,
    servers: Vec<String>,
    on: &'static Setting<bool>,
    /// Whether to run the copy in the plugins folder, for one that comes with Tarkka and has one.
    local: Option<&'static Setting<bool>>,
    /// By the kind of folder.
    folders: Vec<(String, &'static Setting<bool>)>,
    /// Whether the build of it installed is trusted, by its fingerprint, for one that asks for
    /// permissions and didn't come with Tarkka, which trusts what does.
    trusted: Option<(String, &'static Setting<bool>)>,
    /// Each with the server and the key it's for.
    options: Vec<(String, String, OptionSetting)>,
}

/// The setting for a server's option, by what the option holds.
#[derive(Clone, Copy)]
enum OptionSetting {
    Text(&'static Setting<String>),
    List(&'static Setting<Vec<String>>),
}

impl OptionSetting {
    fn value(self, scope: Scope, cx: &App) -> OptionValue {
        match self {
            Self::Text(setting) => OptionValue::Text(setting.get_in(scope, cx)),
            Self::List(setting) => OptionValue::List(setting.get_in(scope, cx)),
        }
    }

    fn while_on(self, on: &'static Setting<bool>) -> &'static dyn AnySetting {
        match self {
            Self::Text(setting) => while_on(setting, on),
            Self::List(setting) => while_on(setting, on),
        }
    }
}

/// Languages that more than one server analyzes.
struct Group {
    id: String,
    server: &'static Setting<String>,
}

impl Pages {
    pub fn new(summaries: Vec<PluginSummary>, providers: Vec<ServerProvider>) -> Self {
        let mut cards = Vec::new();
        let plugins: Vec<_> = (summaries.iter())
            .map(|plugin| {
                let is_repeated = summaries.iter().filter(|it| it.name == plugin.name).count() > 1;
                let name = if is_repeated {
                    format!("{} ({})", plugin.name, plugin.id)
                } else {
                    plugin.name.clone()
                };
                let page = Page::new(&CATEGORY, leak(name));
                plugin_page(plugin, &providers, page, &mut cards)
            })
            .collect();
        let groups = group_settings(&plugins, &providers, &mut cards);
        Self {
            summaries,
            providers,
            plugins,
            groups,
            cards,
        }
    }

    /// Whether they were made for just these.
    pub fn are_for(&self, summaries: &[PluginSummary], providers: &[ServerProvider]) -> bool {
        self.summaries == summaries && self.providers == providers
    }

    /// Lists them in Settings, instead of the ones before. Returns what's wrong with their values
    /// in the settings files.
    pub fn declare(&self, cx: &mut App) -> Vec<String> {
        Settings::replace(&CATEGORY, self.cards.iter().cloned(), cx)
    }

    pub fn sources(&self) -> impl Iterator<Item = PluginSource> {
        self.summaries.iter().map(|plugin| plugin.source)
    }

    pub fn folders_off(&self, cx: &App) -> FoldersOff {
        let folders = self.plugins.iter().flat_map(|plugin| {
            (plugin.folders.iter()).map(|(kind, on)| (plugin.id.clone(), kind.clone(), on))
        });
        folders
            .filter(|(.., on)| !on.get_in(Scope::Everywhere, cx))
            .map(|(plugin, kind, _)| (plugin, kind))
            .collect()
    }

    pub fn trusted(&self, cx: &App) -> Trusted {
        let asking = (self.plugins.iter())
            .filter_map(|plugin| plugin.trusted.as_ref().map(|trusted| (&plugin.id, trusted)));
        asking
            .filter(|(_, (_, on))| on.get_in(Scope::Everywhere, cx))
            .map(|(id, (fingerprint, _))| (id.clone(), fingerprint.clone()))
            .collect()
    }

    pub fn plugin_choices(&self, cx: &App) -> PluginChoices {
        let ids = |wanted: &dyn Fn(&PluginPage) -> bool| -> BTreeSet<String> {
            let plugins = self.plugins.iter().filter(|plugin| wanted(plugin));
            plugins.map(|plugin| plugin.id.clone()).collect()
        };
        // A project can turn on one that's off everywhere else.
        let projects = cx.global::<Settings>().projects().map(Scope::Project);
        let scopes: Vec<_> = projects.chain([Scope::Everywhere]).collect();
        PluginChoices {
            off: ids(&|plugin| !scopes.iter().any(|&scope| plugin.on.get_in(scope, cx))),
            local: ids(&|plugin| {
                (plugin.local).is_some_and(|local| local.get_in(Scope::Everywhere, cx))
            }),
        }
    }

    pub fn server_choices(&self, scope: Scope, cx: &App) -> ServerChoices {
        let mut options: HashMap<String, model::ServerOptions> = HashMap::new();
        for (server, key, setting) in self.plugins.iter().flat_map(|plugin| &plugin.options) {
            let options = options.entry(server.clone()).or_default();
            options.insert(key.clone(), setting.value(scope, cx));
        }
        ServerChoices {
            servers: (self.groups.iter())
                .map(|group| (group.id.clone(), Some(group.server.get_in(scope, cx))))
                .collect(),
            off: (self.plugins.iter())
                .filter(|plugin| !plugin.on.get_in(scope, cx))
                .flat_map(|plugin| plugin.servers.iter().cloned())
                .collect(),
            options,
        }
    }
}

fn plugin_page(
    plugin: &PluginSummary,
    providers: &[ServerProvider],
    page: Page,
    cards: &mut Vec<Card>,
) -> PluginPage {
    let id = &plugin.id;
    let on = forever(Setting {
        key: leak(format!("plugins.{id}.enabled")),
        name: "Enabled",
        description: leak(about(plugin)),
        default: true,
        control: Control::Switch(|_, _| {
            [
                Choice::new(false, "Off")
                    .note("Nothing of it runs, so its files keep only their syntax colors"),
                Choice::new(true, "On"),
            ]
        }),
    });
    cards.push((page, Scopes::Both, vec![on]));

    // For the machine, or a project's own settings could have Tarkka run something else.
    let local = plugin.has_local_copy.then(|| {
        forever(Setting {
            key: leak(format!("plugins.{id}.use_own_copy")),
            name: "Use my own copy",
            description: "Runs the copy in your plugins folder instead of the one that comes with \
                          Tarkka, for working on the plugin",
            default: false,
            control: Control::Switch(|_, _| {
                [
                    Choice::new(false, "Off"),
                    Choice::new(true, "On").note("Tarkka doesn't check or update your copy"),
                ]
            }),
        })
    });
    if let Some(local) = local {
        cards.push((page, Scopes::EverywhereOnly, vec![local]));
    }

    let asks = plugin.source == PluginSource::Installed && !plugin.permissions.is_empty();
    let trusted = asks.then(|| (plugin.fingerprint.clone(), trust_setting(plugin)));
    if let Some((_, trusted)) = &trusted {
        let listed: Vec<&'static dyn AnySetting> = vec![while_on(trusted, on)];
        cards.push((page, Scopes::EverywhereOnly, listed));
    }

    let folders: Vec<_> = (plugin.folders.iter())
        .map(|folder| (folder.kind.clone(), folder_setting(id, folder)))
        .collect();
    let jdks = Jdks::of(plugin, &folders);

    let mut options = Vec::new();
    for server in providers {
        if !plugin.servers.contains(&server.id) || server.options.is_empty() {
            continue;
        }
        let card = page.card(leak(format!("{} settings", server.label)));
        let mut listed: Vec<&'static dyn AnySetting> = Vec::new();
        for option in &server.options {
            let setting = option_setting(id, server, option, &jdks);
            options.push((server.id.clone(), option.key.clone(), setting));
            listed.push(setting.while_on(on));
        }
        // A project can have its own, even of what lends files: a project's settings file is in the
        // user's config folder, and nothing in a repository can change one.
        cards.push((card, Scopes::Both, listed));
    }

    let listed: Vec<&'static dyn AnySetting> = (folders.iter())
        .map(|(_, setting)| while_on(*setting, on) as &'static dyn AnySetting)
        .collect();
    let card = page.card("Folders outside the project it reads");
    cards.push((card, Scopes::EverywhereOnly, listed));

    PluginPage {
        id: id.clone(),
        servers: plugin.servers.clone(),
        on,
        local,
        folders,
        trusted,
        options,
    }
}

/// What `plugin` does, its version and where it's from.
fn about(plugin: &PluginSummary) -> String {
    let (alone, from) = match plugin.source {
        PluginSource::Tarkka | PluginSource::Bundled => ("It comes with Tarkka", "with Tarkka"),
        PluginSource::Installed => ("It's in your plugins folder", "from your plugins folder"),
    };
    let does = plugin.description.trim_end_matches('.');
    let mut about = match (does, plugin.version.as_str()) {
        ("", "") => alone.to_owned(),
        ("", version) => format!("Version {version}, {from}"),
        (does, "") => format!("{does}. {alone}"),
        (does, version) => format!("{does}. Version {version}, {from}"),
    };
    if plugin.source == PluginSource::Bundled && plugin.servers.is_empty() {
        about.push_str(". It isn't downloaded yet");
    }
    about
}

/// The JDKs on this machine, and whether a plugin reads them, for its options that choose one.
struct Jdks {
    found: Vec<FoundFolder>,
    on: Option<&'static Setting<bool>>,
}

impl Jdks {
    const KIND: &str = "jdks";

    /// Those `plugin` asks for, given the setting for each kind of folder it does.
    fn of(plugin: &PluginSummary, folders: &[(String, &'static Setting<bool>)]) -> Self {
        let asked = plugin.folders.iter().find(|it| it.kind == Self::KIND);
        Self {
            found: asked.map_or_else(Vec::new, |folder| folder.found.clone()),
            on: (folders.iter()).find_map(|(kind, on)| (kind == Self::KIND).then_some(*on)),
        }
    }

    /// Each by its path, after leaving the choice to the plugin.
    fn choices(&self) -> Choices<String> {
        let on = self.on;
        let found: Vec<_> = (self.found.iter())
            .map(|jdk| {
                let path = jdk.path.display().to_string();
                let name = jdk.name.clone().unwrap_or_else(|| path.clone());
                (name, path, jdk.path.clone())
            })
            .collect();
        forever(move |_: Scope, cx: &App| {
            let is_off = on.is_some_and(|on| !on.get_in(Scope::Everywhere, cx));
            let jdks = found.iter().map(|(name, value, path)| {
                let choice = Choice::new(value.clone(), name.clone());
                if is_off {
                    choice.warning("The plugin can't read it, as Installed JDKs is off below")
                } else {
                    choice.file_note("It's in", path.clone())
                }
            });
            let automatic = Choice::new(String::new(), "Automatic");
            std::iter::once(automatic).chain(jdks).collect()
        })
    }
}

/// Shows two to four choices side by side, or more in a select.
fn option_setting(
    plugin: &str,
    server: &ServerProvider,
    option: &ServerOption,
    jdks: &Jdks,
) -> OptionSetting {
    let key = leak(format!(
        "plugins.{plugin}.servers.{}.{}",
        server.id, option.key
    ));
    let name = leak(option.name.clone());
    let description = leak(option.description.clone());
    let text = |default: String, control: Control<String>| {
        OptionSetting::Text(forever(Setting {
            key,
            name,
            description,
            default,
            control,
        }))
    };
    let list = |control: Control<Vec<String>>| {
        OptionSetting::List(forever(Setting {
            key,
            name,
            description,
            default: Vec::new(),
            control,
        }))
    };
    match &option.kind {
        OptionKind::Choice(choices) => {
            let default = choices.first().map(|(value, _)| value.clone());
            let choices: Vec<_> = (choices.iter())
                .map(|(value, label)| Choice::new(value.clone(), label.clone()))
                .collect();
            let count = choices.len();
            let choices: Choices<String> = forever(move |_: Scope, _: &App| choices.clone());
            let control = match count {
                2..=4 => Control::Segmented(choices),
                _ => Control::Select(choices),
            };
            text(default.unwrap_or_default(), control)
        }
        // Open, as the file can name one that isn't on this machine now.
        OptionKind::Jdk => text(String::new(), Control::OpenSelect(jdks.choices())),
        OptionKind::Strings => list(Control::Strings),
        OptionKind::Paths => list(Control::Paths),
    }
}

/// Whether the plugin called `plugin` may read the folders of `folder`'s kind, which lists them.
fn folder_setting(plugin: &str, folder: &PluginFolder) -> &'static Setting<bool> {
    let found: Vec<_> = (folder.found.iter())
        .map(|folder| folder.path.display().to_string())
        .collect();
    let reads = match found.as_slice() {
        [] => "There are none on this machine".to_owned(),
        [one] => format!("It reads {one}"),
        many => format!("It reads {} of them: {}", many.len(), many.join(", ")),
    };
    forever(Setting {
        key: leak(format!("plugins.{plugin}.folders.{}", folder.kind)),
        name: leak(folder.label.clone()),
        description: leak(format!("{}. {reads}", folder.why.trim_end_matches('.'))),
        default: true,
        control: Control::Switch(|_, _| {
            [
                Choice::new(false, "Off").note("Servers that start from now on can't read them"),
                Choice::new(true, "On"),
            ]
        }),
    })
}

/// Whether the build of `plugin` installed may do what it asks.
fn trust_setting(plugin: &PluginSummary) -> &'static Setting<bool> {
    let asks: Vec<_> = (plugin.permissions.iter())
        .map(|permission| {
            let why = permission.why.trim_end_matches('.');
            format!("{}: {why}.", permission.label)
        })
        .collect();
    forever(Setting {
        key: leak(format!(
            "plugins.{}.trusted.{}",
            plugin.id, plugin.fingerprint
        )),
        name: "Trusted",
        description: leak(format!(
            "{} Only trust a plugin you know: what it does can depend on the project, which a \
             pull request can change. An update to it is trusted only once you trust it again",
            asks.join(" ")
        )),
        default: false,
        control: Control::Switch(|_, _| {
            [
                Choice::new(false, "Off"),
                Choice::new(true, "On").note("Servers that start from now on may do what it asks"),
            ]
        }),
    })
}

/// A choice of server for each group of languages that has more than one, listed while more than
/// one of them is on.
fn group_settings(
    plugins: &[PluginPage],
    providers: &[ServerProvider],
    cards: &mut Vec<Card>,
) -> Vec<Group> {
    let mut groups: Vec<Vec<&ServerProvider>> = Vec::new();
    for provider in providers {
        match (groups.iter_mut()).find(|servers| servers[0].group.id == provider.group.id) {
            Some(servers) => servers.push(provider),
            None => groups.push(vec![provider]),
        }
    }
    let mut made = Vec::new();
    let mut listed: Vec<&'static dyn AnySetting> = Vec::new();
    for servers in groups.iter().filter(|servers| servers.len() > 1) {
        let group = &servers[0].group;
        // With the switch of the plugin each is from.
        let offered: &'static Vec<_> = forever(
            (servers.iter())
                .map(|server| {
                    let plugin = plugins.iter().find(|it| it.servers.contains(&server.id));
                    let on = plugin.map(|plugin| plugin.on);
                    (server.id.clone(), server.label.clone(), on)
                })
                .collect(),
        );
        let is_on = |on: Option<&'static Setting<bool>>, scope: Scope, cx: &App| {
            on.is_none_or(|on| on.get_in(scope, cx))
        };
        let server = forever(Setting {
            key: leak(format!("languages.{}.server", group.id)),
            name: leak(group.name.clone()),
            description: leak(format!(
                "Which language server analyzes {} files",
                group.name
            )),
            default: servers[0].id.clone(),
            // Open, as the file can name a server whose plugin isn't installed now.
            control: Control::OpenSelect(forever(move |scope: Scope, cx: &App| {
                let choices = offered.iter().map(|(id, label, on)| {
                    let choice = Choice::new(id.clone(), label.clone());
                    if is_on(*on, scope, cx) {
                        choice
                    } else {
                        choice.warning("Its plugin is off, so another server analyzes them")
                    }
                });
                choices.collect()
            })),
        });
        listed.push(forever(ShownWhen {
            setting: server,
            when: Box::new(move |scope, cx| {
                let on = offered.iter().filter(|(.., on)| is_on(*on, scope, cx));
                on.count() > 1
            }),
        }));
        made.push(Group {
            id: group.id.clone(),
            server,
        });
    }
    cards.push((Page::new(&CATEGORY, "Languages"), Scopes::Both, listed));
    made
}

/// Lists `setting` while its plugin is `on`.
fn while_on<T>(
    setting: &'static Setting<T>,
    on: &'static Setting<bool>,
) -> &'static ShownWhen<Setting<T>>
where
    Setting<T>: AnySetting,
{
    forever(ShownWhen {
        setting,
        when: Box::new(move |scope, cx| on.get_in(scope, cx)),
    })
}

/// A setting made at runtime needs its name for as long as the app runs.
fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// The settings store needs a setting for as long as the app runs.
fn forever<T>(setting: T) -> &'static T {
    Box::leak(Box::new(setting))
}
