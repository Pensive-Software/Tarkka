//! One kind of a project's run configurations as a table in Settings: a row opens in place to
//! edit it or move it to the other kind Tarkka saves, and a new one is typed into the last row.
//! A package.json's scripts are only listed.

use components::{
    Arrival, Button, ButtonStyle, Card, IconName, Kbd, RowBounds, RunField, RunRow, RunTable,
    SegmentedControl, draw_again,
};
use gpui::{
    AnyElement, App, Bounds, Context, Empty, Entity, EventEmitter, Focusable, Pixels, SharedString,
    Subscription, Task, Window, actions, div, prelude::*,
};
use model::{
    PACKAGE_FILE, PROJECT_FILE, PackageFile, ProjectId, Projects, Rename, RunConfig, RunKind,
};
use settings::{Scope, Settings};
use theme::{ActiveTheme, Typeset};

use super::{PACKAGE_SCRIPTS, run_configs, saved_configs, set_local};
use crate::{
    key_binding,
    text_input::{Changed, TextInput},
    view_callback, view_callback_with,
};

actions!(run_configs, [SaveRunConfig, CloseRunConfig, OtherField]);

const CONTEXT: &str = "RunConfigRow";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("enter", SaveRunConfig, Some(CONTEXT), cx),
        key_binding("escape", CloseRunConfig, Some(CONTEXT), cx),
        // With two fields, the next one is also the one before.
        key_binding("tab", OtherField, Some(CONTEXT), cx),
        key_binding("shift-tab", OtherField, Some(CONTEXT), cx),
    ]);
}

pub(crate) struct RunConfigsView {
    projects: Entity<Projects>,
    project: ProjectId,
    kind: RunKind,
    open: Option<OpenRow>,
    /// Where the open row was last laid out, for a configuration moved from it to slide from.
    open_bounds: RowBounds,
    /// A configuration moved here from the other kind, sliding into its row.
    arriving: Option<Arriving>,
    /// Counts arrivals, so each one's slide starts over.
    arrivals: usize,
    _subscriptions: [Subscription; 2],
}

/// A configuration was moved to the other kind from where its row was, for the other kind's
/// table to slide it into place.
pub(crate) struct Moved {
    pub to: RunKind,
    pub name: String,
    pub from: Bounds<Pixels>,
}

impl EventEmitter<Moved> for RunConfigsView {}

/// The button beside the repository that isn't trusted was pressed.
pub struct AskTrust;

impl EventEmitter<AskTrust> for RunConfigsView {}

struct Arriving {
    name: String,
    from: Bounds<Pixels>,
    /// Where its row lands, once laid out.
    landing: RowBounds,
    _done: Task<()>,
}

struct OpenRow {
    /// The name of the configuration being edited among this kind's, or `None` for a new one.
    editing: Option<String>,
    name: Entity<TextInput>,
    command: Entity<TextInput>,
    /// Whose it's saved as, which the For switch changes.
    kind: RunKind,
    /// Why what's typed can't be saved, until it's edited.
    refused: Option<Refusal>,
    /// Being written, so it isn't saved twice or closed under the write.
    saving: bool,
    _edited: [Subscription; 2],
}

#[derive(Debug, PartialEq)]
struct Refusal {
    field: Field,
    why: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    Name,
    Command,
}

impl RunConfigsView {
    pub(crate) fn new(
        projects: Entity<Projects>,
        project: ProjectId,
        kind: RunKind,
        cx: &mut Context<Self>,
    ) -> Self {
        let read = cx.observe(&projects, |view, _, cx| view.close_if_gone(cx));
        let saved = cx.observe_global::<Settings>(Self::close_if_gone);
        Self {
            projects,
            project,
            kind,
            open: None,
            open_bounds: RowBounds::default(),
            arriving: None,
            arrivals: 0,
            _subscriptions: [read, saved],
        }
    }

    fn configs(&self, cx: &App) -> Vec<RunConfig> {
        self.configs_of(self.kind, cx)
    }

    fn configs_of(&self, kind: RunKind, cx: &App) -> Vec<RunConfig> {
        let all = run_configs(self.projects.read(cx), self.project, cx);
        all.into_iter()
            .filter(|config| config.kind == kind)
            .collect()
    }

    /// Whether `kind`'s configurations can be changed: the user's own always, the project's once
    /// its repository is trusted, and a package.json's never.
    fn can_change(&self, kind: RunKind, cx: &App) -> bool {
        match kind {
            RunKind::Project => self.projects.read(cx).trusts(self.project) == Some(true),
            RunKind::Local => true,
            RunKind::Script => false,
        }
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
            editing: editing.map(|it| it.name),
            _edited: [cx.subscribe(&name, clear), cx.subscribe(&command, clear)],
            name,
            command,
            kind: self.kind,
            refused: None,
            saving: false,
        });
        cx.notify();
    }

    fn save_as(&mut self, kind: RunKind, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.kind = kind;
            open.refused = None;
        }
        cx.notify();
    }

    /// Slides `moved` into its row here, from the other kind's table. With motion reduced, it's
    /// simply there.
    pub(crate) fn arrive(&mut self, moved: &Moved, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        self.arrivals += 1;
        let done = cx.spawn(async move |view, cx| {
            // Room for the write that brings its row, and the frame that measures where it lands.
            let landing = std::time::Duration::from_millis(250);
            cx.background_executor()
                .timer(RunTable::SLIDE + landing)
                .await;
            view.update(cx, |view, cx| {
                view.arriving = None;
                cx.notify();
            })
            .ok();
        });
        self.arriving = Some(Arriving {
            name: moved.name.clone(),
            from: moved.from,
            landing: RowBounds::default(),
            _done: done,
        });
        cx.notify();
    }

    fn close(&mut self, _: &CloseRunConfig, _: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
    }

    fn other_field(&mut self, _: &OtherField, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let (name, command) = (open.name.focus_handle(cx), open.command.focus_handle(cx));
        let other = if name.is_focused(window) {
            command
        } else {
            name
        };
        window.focus(&other, cx);
    }

    /// Saves what the open row holds, as the kind its For switch says, or says on it why it
    /// can't.
    fn save(&mut self, _: &SaveRunConfig, _: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_ref().filter(|open| !open.saving) else {
            return;
        };
        let all = saved_configs(self.projects.read(cx), self.project, cx);
        let editing = open.editing.as_deref().map(|name| (self.kind, name));
        let typed = check(
            open.name.read(cx).text(),
            open.command.read(cx).text(),
            open.kind,
            editing,
            &all,
        );
        let config = match typed {
            Ok(config) => config,
            Err(refusal) => return self.refuse(refusal, cx),
        };
        let mut lists = Lists::default();
        let mut here = self.configs(cx);
        let index = self.editing(&here);
        let moved = (config.kind != self.kind).then(|| config.name.clone());
        if moved.is_some() {
            let to = config.kind;
            let mut there = self.configs_of(to, cx);
            there.push(config);
            lists.set_kind(to, there);
            if let Some(index) = index {
                here.remove(index);
                lists.set_kind(self.kind, here);
            }
        } else {
            match index {
                Some(index) => {
                    let was = std::mem::replace(&mut here[index], config);
                    lists.renamed = (was.name != here[index].name).then(|| Rename {
                        from: was.name,
                        to: here[index].name.clone(),
                    });
                }
                None => here.push(config),
            }
            lists.set_kind(self.kind, here);
        }
        self.write(lists, moved, cx);
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let mut configs = self.configs(cx);
        let Some(index) = self.editing(&configs) else {
            return;
        };
        configs.remove(index);
        let mut lists = Lists::default();
        lists.set_kind(self.kind, configs);
        self.write(lists, None, cx);
    }

    /// Where the configuration the open row edits is among `configs`, if it edits one.
    fn editing(&self, configs: &[RunConfig]) -> Option<usize> {
        let name = self.open.as_ref()?.editing.as_ref()?;
        configs.iter().position(|config| config.name == *name)
    }

    /// Closes the open row once the configuration it edits is gone, such as deleted in another
    /// window or by hand in the file.
    fn close_if_gone(&mut self, cx: &mut Context<Self>) {
        let edits = self
            .open
            .as_ref()
            .is_some_and(|open| open.editing.is_some() && !open.saving);
        if edits && self.editing(&self.configs(cx)).is_none() {
            self.open = None;
        }
        cx.notify();
    }

    /// Saves `lists`, closing the open row, or says on the row why they couldn't be. The user's
    /// own go first, since they save at once and can be put back if the project's file fails.
    /// A configuration `moved` to the other kind is said to have gone first, so the other table
    /// hides it from its first frame there.
    fn write(&mut self, lists: Lists, moved: Option<String>, cx: &mut Context<Self>) {
        let refusal = |why: SharedString| Refusal {
            field: Field::Name,
            why,
        };
        let Some(open) = &mut self.open else { return };
        open.saving = true;
        if let (Some(name), Some(from)) = (moved, self.open_bounds.get()) {
            cx.emit(Moved {
                to: open.kind,
                name,
                from,
            });
        }
        let project = self.project;
        let local_before = self.configs_of(RunKind::Local, cx);
        if let Some(local) = &lists.local
            && !set_local(project, local, cx)
        {
            let why = "Your settings file for this project has a mistake, so it can't be saved";
            return self.refuse(refusal(why.into()), cx);
        }
        let Some(shared) = lists.project else {
            return self.saved(cx);
        };
        let saving = self.projects.update(cx, |projects, cx| {
            projects.set_run_configs(project, shared, lists.renamed, cx)
        });
        let put_back = lists.local.is_some().then_some(local_before);
        cx.spawn(async move |view, cx| {
            let saved = saving.await;
            view.update(cx, |view, cx| match saved {
                Ok(()) => view.saved(cx),
                Err(_) => {
                    if let Some(local) = put_back {
                        set_local(project, &local, cx);
                    }
                    view.refuse(refusal(format!("Couldn't save {PROJECT_FILE}").into()), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
    }

    fn refuse(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.refused = Some(refusal);
            open.saving = false;
        }
        cx.notify();
    }

    /// In the draft's place while the project's repository isn't trusted, which its file needs
    /// before Tarkka changes it.
    fn untrusted_row(&self, cx: &mut Context<Self>) -> RunRow {
        let name = self
            .projects
            .read(cx)
            .project(self.project)
            .map(|project| project.name.clone())
            .unwrap_or_default();
        let trust = view_callback(cx, |_: &mut Self, _, cx| cx.emit(AskTrust));
        RunRow::Note {
            icon: IconName::ShieldOff,
            text: format!("{name} isn't trusted, so these can't be changed").into(),
            action: div()
                .debug_selector(|| "trust-project".into())
                .child(
                    Button::new("trust", format!("Trust {name}…"))
                        .style(ButtonStyle::Secondary)
                        .small()
                        .on_click(trust),
                )
                .into_any_element(),
        }
    }

    /// What to say over the package.json's scripts, or what shows in place of them: why there are
    /// none, or nothing while they aren't listed.
    fn scripts_or_note(&self, cx: &App) -> Result<SharedString, AnyElement> {
        if !PACKAGE_SCRIPTS.get_in(Scope::Project(self.project), cx) {
            return Err(Empty.into_any_element());
        }
        let why = match self.projects.read(cx).package_file(self.project) {
            PackageFile::Read { manager, scripts } if !scripts.is_empty() => {
                let name = manager.name();
                return Ok(format!("Run with {name}. Change them in {PACKAGE_FILE}").into());
            }
            PackageFile::Read { .. } => format!("{PACKAGE_FILE} has no scripts"),
            PackageFile::Missing => format!("There's no {PACKAGE_FILE} at the project's root"),
            PackageFile::Invalid => {
                format!("{PACKAGE_FILE} isn't valid JSON, so its scripts aren't listed")
            }
        };
        let density = cx.density();
        let row = div()
            .debug_selector(|| "no-package-scripts".into())
            .px_3p5()
            .py_2p5()
            .typeset(density.small)
            .text_color(cx.theme().colors.text_muted)
            .child(why);
        Err(Card::new("no-package-scripts")
            .rows([row])
            .into_any_element())
    }

    /// The open row: its fields, and under them its buttons, or how to add it.
    fn open_row(&self, open: &OpenRow, window: &Window, cx: &mut Context<Self>) -> RunRow {
        let colors = &cx.theme().colors;
        let refused = open.refused.as_ref();
        let row_field = |input: &Entity<TextInput>, field: Field| RunField {
            focused: input.focus_handle(cx).is_focused(window),
            refused: refused.is_some_and(|refusal| refusal.field == field),
            input: input.clone().into_any_element(),
        };
        let note = refused.map(|refusal| {
            div()
                .text_color(colors.text_strong)
                .child(refusal.why.clone())
        });
        let movable = RunKind::SAVED.iter().all(|kind| self.can_change(*kind, cx));
        let switch = movable.then(|| {
            let selected = RunKind::SAVED.iter().position(|kind| *kind == open.kind);
            div()
                .flex()
                .items_center()
                .gap_2()
                .pl_1p5()
                .text_color(colors.text_muted)
                .child("For")
                .child(
                    SegmentedControl::new("for", ["Everyone", "Only you"], selected)
                        .compact()
                        .on_select(view_callback_with(
                            cx,
                            move |view: &mut Self, index, _, cx| {
                                view.save_as(RunKind::SAVED[index], cx)
                            },
                        )),
                )
        });
        let below = match open.editing {
            Some(_) => div()
                .flex()
                .items_center()
                .gap_2()
                .children(switch)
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
            name: row_field(&open.name, Field::Name),
            command: row_field(&open.command, Field::Command),
            below: below.into_any_element(),
        }
    }
}

/// New lists of configurations to save. A kind left `None` stays as it is.
#[derive(Default)]
struct Lists {
    project: Option<Vec<RunConfig>>,
    local: Option<Vec<RunConfig>>,
    renamed: Option<Rename>,
}

impl Lists {
    fn set_kind(&mut self, kind: RunKind, configs: Vec<RunConfig>) {
        match kind {
            RunKind::Project => self.project = Some(configs),
            RunKind::Local => self.local = Some(configs),
            RunKind::Script => {}
        }
    }
}

/// The configuration typed into a row, saved as `kind`'s, or why it can't be among `all` of the
/// project's. `editing` is the kind and name of the one it edits, if it isn't a new one.
fn check(
    name: &str,
    command: &str,
    kind: RunKind,
    editing: Option<(RunKind, &str)>,
    all: &[RunConfig],
) -> Result<RunConfig, Refusal> {
    let (name, command) = (name.trim(), command.trim());
    let refuse = |field, why: String| {
        Err(Refusal {
            field,
            why: why.into(),
        })
    };
    if name.is_empty() {
        return refuse(Field::Name, "Give it a name".into());
    }
    if command.is_empty() {
        return refuse(Field::Command, "Give it a command to run".into());
    }
    let taken = all
        .iter()
        .find(|other| other.name == name && editing != Some((other.kind, other.name.as_str())));
    let table = editing.map_or(kind, |(kind, _)| kind);
    if let Some(other) = taken {
        return refuse(
            Field::Name,
            match (other.kind == table, other.kind) {
                (true, _) => format!("There's already one called {name}"),
                (false, RunKind::Project) => format!("The project has one called {name}"),
                (false, RunKind::Local | RunKind::Script) => {
                    format!("You have a local one called {name}")
                }
            },
        );
    }
    Ok(RunConfig {
        name: name.into(),
        command: command.into(),
        kind,
        script: None,
    })
}

impl Render for RunConfigsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let configs = self.configs(cx);
        let open = self.open.as_ref();
        let editable = self.can_change(self.kind, cx);
        let mut rows: Vec<RunRow> = Vec::new();
        let editing = self.editing(&configs);
        let open_at = open.map(|_| editing.unwrap_or(configs.len()));
        let arriving = self.arriving.as_ref().and_then(|arriving| {
            let index = configs.iter().position(|it| it.name == arriving.name)?;
            let arrival = arriving.landing.get().map(|landing| Arrival {
                id: ("run-arrival", self.arrivals).into(),
                from: arriving.from.origin,
                to: landing.origin,
                width: arriving.from.size.width,
            });
            if arrival.is_none() {
                draw_again(window);
            }
            Some((index, arriving.landing.clone(), arrival))
        });
        for (index, config) in configs.into_iter().enumerate() {
            rows.push(match open.filter(|_| editing == Some(index)) {
                Some(open) => self.open_row(open, window, cx),
                None => RunRow::Saved {
                    command: config.does().to_owned().into(),
                    name: config.name.into(),
                },
            });
        }
        if editable {
            rows.push(match open.filter(|open| open.editing.is_none()) {
                Some(open) => self.open_row(open, window, cx),
                None => RunRow::Draft,
            });
        } else if self.kind == RunKind::Project && self.projects.read(cx).untrusted(self.project) {
            rows.push(self.untrusted_row(cx));
        }
        let density = cx.density();
        let (id, description) = match self.kind {
            RunKind::Project => (
                "project-runs",
                format!("Everyone, through {PROJECT_FILE}").into(),
            ),
            RunKind::Local => ("local-runs", "Only you, in every worktree".into()),
            RunKind::Script => match self.scripts_or_note(cx) {
                Ok(description) => ("package-scripts", description),
                Err(note) => return note,
            },
        };
        div()
            .debug_selector(move || id.into())
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::other_field))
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
            .child({
                let table = RunTable::new(id, rows)
                    .editable(editable)
                    .on_click(view_callback_with(cx, Self::open));
                let table = match open_at {
                    Some(index) => table.track(index, self.open_bounds.clone()),
                    None => table,
                };
                match arriving {
                    Some((index, landing, arrival)) => {
                        table.track(index, landing).arriving(index, arrival)
                    }
                    None => table,
                }
            })
            .into_any_element()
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
mod tests;
