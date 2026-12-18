//! One kind of a project's run configurations as a table in Settings: a row opens in place to
//! edit it, and a new one is typed into the last row.

use components::{Button, ButtonStyle, Kbd, RunField, RunRow, RunTable};
use gpui::{
    App, Context, Entity, Focusable, SharedString, Subscription, Window, actions, div, prelude::*,
};
use model::{ProjectId, Projects, RunConfig, RunKind};
use settings::Settings;
use theme::{ActiveTheme, Typeset};

use super::{run_configs, set_local};
use crate::{
    key_binding,
    text_input::{Changed, TextInput},
    view_callback, view_callback_with,
};

actions!(run_configs, [SaveRunConfig, CloseRunConfig]);

const CONTEXT: &str = "RunConfigRow";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("enter", SaveRunConfig, Some(CONTEXT), cx),
        key_binding("escape", CloseRunConfig, Some(CONTEXT), cx),
    ]);
}

pub(crate) struct RunConfigsView {
    projects: Entity<Projects>,
    project: ProjectId,
    kind: RunKind,
    /// The row open to edit a configuration or to add one.
    open: Option<OpenRow>,
    _subscriptions: [Subscription; 2],
}

struct OpenRow {
    /// Where the configuration being edited is among this kind's, or `None` for a new one.
    editing: Option<usize>,
    name: Entity<TextInput>,
    command: Entity<TextInput>,
    /// Why what's typed can't be saved, until it's edited.
    refused: Option<Refusal>,
    _edited: [Subscription; 2],
}

#[derive(Debug, PartialEq)]
struct Refusal {
    /// The field it's about.
    command: bool,
    why: SharedString,
}

impl RunConfigsView {
    pub(crate) fn new(
        projects: Entity<Projects>,
        project: ProjectId,
        kind: RunKind,
        cx: &mut Context<Self>,
    ) -> Self {
        let read = cx.observe(&projects, |_, _, cx| cx.notify());
        let saved = cx.observe_global::<Settings>(|_, cx| cx.notify());
        Self {
            projects,
            project,
            kind,
            open: None,
            _subscriptions: [read, saved],
        }
    }

    /// This kind's configurations, in order.
    fn configs(&self, cx: &App) -> Vec<RunConfig> {
        let all = run_configs(self.projects.read(cx), self.project, cx);
        all.into_iter()
            .filter(|config| config.kind == self.kind)
            .collect()
    }

    /// Whether its configurations can be changed here. The project's are only read for now.
    fn editable(&self) -> bool {
        self.kind == RunKind::Local
    }

    /// Opens the configuration at `index` to edit it, or the draft past the last one to add one.
    fn open(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let editing = self.configs(cx).get(index).cloned();
        let input = |text: Option<&String>, placeholder: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder(placeholder, cx);
                if let Some(text) = text {
                    input.set_text(text.clone(), cx);
                }
                input
            })
        };
        let name = input(editing.as_ref().map(|it| &it.name), "Name", cx);
        let command = input(editing.as_ref().map(|it| &it.command), "Command to run", cx);
        let clear = |view: &mut Self, _, _: &Changed, cx: &mut Context<Self>| {
            if let Some(open) = &mut view.open {
                open.refused = None;
            }
            cx.notify();
        };
        window.focus(&name.focus_handle(cx), cx);
        self.open = Some(OpenRow {
            editing: editing.map(|_| index),
            _edited: [cx.subscribe(&name, clear), cx.subscribe(&command, clear)],
            name,
            command,
            refused: None,
        });
        cx.notify();
    }

    fn close(&mut self, _: &CloseRunConfig, _: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
    }

    /// Saves what the open row holds, or says on it why it can't.
    fn save(&mut self, _: &SaveRunConfig, _: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let all = run_configs(self.projects.read(cx), self.project, cx);
        let typed = check(
            open.name.read(cx).text(),
            open.command.read(cx).text(),
            (self.kind, open.editing),
            &all,
        );
        let mut configs = self.configs(cx);
        match (typed, open.editing) {
            (Err(refusal), _) => return self.refuse(refusal, cx),
            (Ok(config), Some(index)) => configs[index] = config,
            (Ok(config), None) => configs.push(config),
        }
        self.write(&configs, cx);
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.open.as_ref().and_then(|open| open.editing) else {
            return;
        };
        let mut configs = self.configs(cx);
        configs.remove(index);
        self.write(&configs, cx);
    }

    /// Makes `configs` this kind's, closing the open row, or says on the row why it couldn't.
    fn write(&mut self, configs: &[RunConfig], cx: &mut Context<Self>) {
        if set_local(self.project, configs, cx) {
            self.open = None;
            cx.notify();
        } else {
            let why = "Your settings file for this project has a mistake, so it can't be saved";
            self.refuse(
                Refusal {
                    command: false,
                    why: why.into(),
                },
                cx,
            );
        }
    }

    fn refuse(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.refused = Some(refusal);
        }
        cx.notify();
    }

    /// The open row: its fields, and under them its buttons, or how to add it.
    fn open_row(&self, open: &OpenRow, window: &Window, cx: &mut Context<Self>) -> RunRow {
        let colors = &cx.theme().colors;
        let refused = open.refused.as_ref();
        let field = |input: &Entity<TextInput>, command: bool| RunField {
            focused: input.focus_handle(cx).is_focused(window),
            refused: refused.is_some_and(|refusal| refusal.command == command),
            input: input.clone().into_any_element(),
        };
        let note = refused.map(|refusal| {
            div()
                .text_color(colors.text_strong)
                .child(refusal.why.clone())
        });
        let below = match open.editing {
            Some(_) => div()
                .flex()
                .items_center()
                .gap_2()
                .children(note)
                .child(div().flex_1())
                .child(
                    Button::new("delete", "Delete")
                        .style(ButtonStyle::Secondary)
                        .small()
                        .on_click(view_callback(cx, |view: &mut Self, _, cx| view.delete(cx))),
                )
                .child(
                    Button::new("cancel", "Cancel")
                        .style(ButtonStyle::Secondary)
                        .small()
                        .on_click(view_callback(cx, |view: &mut Self, window, cx| {
                            view.close(&CloseRunConfig, window, cx)
                        })),
                )
                .child(
                    Button::new("save", "Save")
                        .style(ButtonStyle::Primary)
                        .small()
                        .on_click(view_callback(cx, |view: &mut Self, window, cx| {
                            view.save(&SaveRunConfig, window, cx)
                        })),
                ),
            None => match note {
                Some(note) => div().child(note),
                None => div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(Kbd::new("Enter"))
                    .child("adds it")
                    .child(div().w_2())
                    .child(Kbd::new("Esc"))
                    .child("clears it"),
            },
        };
        RunRow::Open {
            name: field(&open.name, false),
            command: field(&open.command, true),
            below: below.into_any_element(),
        }
    }
}

/// The configuration typed into a row of `kind`'s, editing the one at `editing` among them or
/// adding one, or why it can't be saved among `all` of the project's.
fn check(
    name: &str,
    command: &str,
    (kind, editing): (RunKind, Option<usize>),
    all: &[RunConfig],
) -> Result<RunConfig, Refusal> {
    let (name, command) = (name.trim(), command.trim());
    let refuse = |command, why: String| {
        Err(Refusal {
            command,
            why: why.into(),
        })
    };
    if name.is_empty() {
        return refuse(false, "Give it a name".into());
    }
    if command.is_empty() {
        return refuse(true, "Give it a command to run".into());
    }
    let mut own = 0;
    for other in all {
        let editing_this = other.kind == kind && editing == Some(own);
        if other.kind == kind {
            own += 1;
        }
        if other.name != name || editing_this {
            continue;
        }
        return refuse(
            false,
            match (other.kind == kind, other.kind) {
                (true, _) => format!("There's already one called {name}"),
                (false, RunKind::Project) => format!("The project has one called {name}"),
                (false, RunKind::Local) => format!("You have a local one called {name}"),
            },
        );
    }
    Ok(RunConfig {
        name: name.into(),
        command: command.into(),
        kind,
    })
}

impl Render for RunConfigsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let configs = self.configs(cx);
        let open = self.open.as_ref();
        let mut rows: Vec<RunRow> = Vec::new();
        for (index, config) in configs.into_iter().enumerate() {
            rows.push(match open.filter(|open| open.editing == Some(index)) {
                Some(open) => self.open_row(open, window, cx),
                None => RunRow::Saved {
                    name: config.name.into(),
                    command: config.command.into(),
                },
            });
        }
        if self.editable() {
            rows.push(match open.filter(|open| open.editing.is_none()) {
                Some(open) => self.open_row(open, window, cx),
                None => RunRow::Draft,
            });
        }
        let density = cx.density();
        let (id, description) = match self.kind {
            RunKind::Project => ("project-runs", "Everyone, through .tarkka/project.toml"),
            RunKind::Local => ("local-runs", "Only you, in every worktree"),
        };
        div()
            .debug_selector(move || id.into())
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::close))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .ml(density.row_padding)
                    .typeset(density.small)
                    .text_color(cx.theme().colors.text_faint)
                    .child(description),
            )
            .child(
                RunTable::new(id, rows)
                    .editable(self.editable())
                    .on_click(view_callback_with(cx, Self::open)),
            )
    }
}

impl RunConfigsView {
    /// Opens the row at `index` as if it had been clicked and `name` and `command` typed, for a
    /// mock or a test.
    #[cfg(any(test, feature = "mocks"))]
    pub(crate) fn typed(
        &mut self,
        index: usize,
        (name, command): (&str, &str),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open(index, window, cx);
        if let Some(open) = &self.open {
            let (name_input, command_input) = (open.name.clone(), open.command.clone());
            name_input.update(cx, |input, cx| input.set_text(name.to_string(), cx));
            command_input.update(cx, |input, cx| input.set_text(command.to_string(), cx));
            window.focus(&command_input.focus_handle(cx), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use model::fixtures::{self, TARKKA};

    use super::*;

    fn config(name: &str, command: &str, kind: RunKind) -> RunConfig {
        RunConfig {
            name: name.into(),
            command: command.into(),
            kind,
        }
    }

    fn why(checked: Result<RunConfig, Refusal>) -> String {
        checked.unwrap_err().why.to_string()
    }

    #[test]
    fn a_configuration_needs_a_name_and_a_command() {
        let local = (RunKind::Local, None);
        assert_eq!(why(check(" ", "cargo run", local, &[])), "Give it a name");
        assert_eq!(
            why(check("trace", "", local, &[])),
            "Give it a command to run"
        );
        let trimmed = check(" trace ", " cargo run ", local, &[]).unwrap();
        assert_eq!(
            (trimmed.name.as_str(), trimmed.command.as_str()),
            ("trace", "cargo run")
        );
    }

    #[test]
    fn a_name_is_refused_where_another_configuration_has_it() {
        let all = [
            config("tarkka", "cargo run", RunKind::Project),
            config("trace", "cargo run", RunKind::Local),
            config("docs", "mdbook serve", RunKind::Local),
        ];
        let adding = (RunKind::Local, None);
        assert_eq!(
            why(check("docs", "x", adding, &all)),
            "There's already one called docs"
        );
        assert_eq!(
            why(check("tarkka", "x", adding, &all)),
            "The project has one called tarkka"
        );
        let project = (RunKind::Project, None);
        assert_eq!(
            why(check("trace", "x", project, &all)),
            "You have a local one called trace"
        );
        // Counted among the local ones, so the project's before them don't shift it.
        assert!(check("docs", "mdbook serve docs", (RunKind::Local, Some(1)), &all).is_ok());
        assert!(check("docs", "x", (RunKind::Local, Some(0)), &all).is_err());
    }

    /// A window on tarkka's local configurations, `local` being the user's settings for it.
    fn local_window<'a>(
        local: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<RunConfigsView>, &'a mut VisualTestContext) {
        crate::test_support::init(cx);
        cx.update(|cx| Settings::load_project(TARKKA.0, local, cx));
        let projects = cx.new(|cx| fixtures::projects(cx));
        cx.add_window_view(|_, cx| RunConfigsView::new(projects, TARKKA, RunKind::Local, cx))
    }

    fn local(view: &Entity<RunConfigsView>, cx: &mut VisualTestContext) -> Vec<(String, String)> {
        view.read_with(cx, |view, cx| {
            view.configs(cx)
                .into_iter()
                .map(|config| (config.name, config.command))
                .collect()
        })
    }

    fn typed(
        view: &Entity<RunConfigsView>,
        row: usize,
        text: (&str, &str),
        cx: &mut VisualTestContext,
    ) {
        view.update_in(cx, |view, window, cx| view.typed(row, text, window, cx));
        cx.run_until_parked();
    }

    fn pair(name: &str, command: &str) -> (String, String) {
        (name.into(), command.into())
    }

    const TRACE: &str = "[[run]]\nname = \"trace\"\ncommand = \"RUST_LOG=debug cargo run\"\n";

    #[gpui::test]
    fn enter_adds_whats_typed_to_your_settings_for_the_project(cx: &mut TestAppContext) {
        let (view, cx) = local_window("", cx);
        typed(&view, 0, ("trace", "RUST_LOG=trace cargo run"), cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(
            local(&view, cx),
            [pair("trace", "RUST_LOG=trace cargo run")]
        );
        assert!(view.read_with(cx, |view, _| view.open.is_none()));
    }

    #[gpui::test]
    fn saving_an_open_row_changes_that_configuration(cx: &mut TestAppContext) {
        let (view, cx) = local_window(TRACE, cx);
        typed(&view, 0, ("trace", "RUST_LOG=trace cargo run"), cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(
            local(&view, cx),
            [pair("trace", "RUST_LOG=trace cargo run")]
        );
    }

    #[gpui::test]
    fn delete_removes_the_open_configuration(cx: &mut TestAppContext) {
        let (view, cx) = local_window(TRACE, cx);
        typed(&view, 0, ("trace", "RUST_LOG=debug cargo run"), cx);
        view.update(cx, |view, cx| view.delete(cx));
        assert_eq!(local(&view, cx), []);
    }

    #[gpui::test]
    fn escape_leaves_the_configurations_as_they_were(cx: &mut TestAppContext) {
        let (view, cx) = local_window(TRACE, cx);
        typed(&view, 0, ("trace", "echo changed"), cx);
        cx.simulate_keystrokes("escape");
        assert_eq!(
            local(&view, cx),
            [pair("trace", "RUST_LOG=debug cargo run")]
        );
        assert!(view.read_with(cx, |view, _| view.open.is_none()));
    }

    #[gpui::test]
    fn a_refused_name_keeps_the_row_open_and_saves_nothing(cx: &mut TestAppContext) {
        let (view, cx) = local_window("", cx);
        typed(&view, 0, ("tarkka", "echo mine"), cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(local(&view, cx), []);
        let refused = view.read_with(cx, |view, _| {
            view.open
                .as_ref()?
                .refused
                .as_ref()
                .map(|it| it.why.clone())
        });
        assert_eq!(
            refused.as_deref(),
            Some("The project has one called tarkka")
        );
    }
}
