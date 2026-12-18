//! One kind of a project's run configurations as a table in Settings: a row opens in place to
//! edit it or move it to the other kind, and a new one is typed into the last row.

use components::{
    Arrival, Button, ButtonStyle, IconName, Kbd, RowBounds, RunField, RunRow, RunTable,
    SegmentedControl,
};
use gpui::{
    App, Bounds, Context, Entity, EventEmitter, Focusable, Pixels, SharedString, Subscription,
    Task, Window, actions, div, prelude::*,
};
use model::{PROJECT_FILE, ProjectId, Projects, Rename, RunConfig, RunKind};
use settings::Settings;
use theme::{ActiveTheme, Typeset};

use super::{run_configs, set_local};
use crate::{
    key_binding,
    project::TrustWanted,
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
impl EventEmitter<TrustWanted> for RunConfigsView {}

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

    /// This kind's configurations, in order.
    fn configs(&self, cx: &App) -> Vec<RunConfig> {
        self.configs_of(self.kind, cx)
    }

    fn configs_of(&self, kind: RunKind, cx: &App) -> Vec<RunConfig> {
        let all = run_configs(self.projects.read(cx), self.project, cx);
        all.into_iter()
            .filter(|config| config.kind == kind)
            .collect()
    }

    /// Whether `kind`'s configurations can be changed: the user's own always, and the project's
    /// once its repository is trusted.
    fn can_change(&self, kind: RunKind, cx: &App) -> bool {
        kind == RunKind::Local || self.projects.read(cx).trusts(self.project) == Some(true)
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

    /// Has the open row saved as `kind`'s.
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

    /// Saves what the open row holds, as the kind its For switch says, or says on it why it
    /// can't.
    fn save(&mut self, _: &SaveRunConfig, _: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_ref().filter(|open| !open.saving) else {
            return;
        };
        let all = run_configs(self.projects.read(cx), self.project, cx);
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
            command: false,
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

    /// Closes the open row once what it held is saved.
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
        let trust = view_callback(cx, |_: &mut Self, _, cx| cx.emit(TrustWanted));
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
        let switch = self.can_change(self.kind.other(), cx).then(|| {
            let selected = RunKind::ALL.iter().position(|kind| *kind == open.kind);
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
                                view.save_as(RunKind::ALL[index], cx)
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
            name: field(&open.name, false),
            command: field(&open.command, true),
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
    let taken = all
        .iter()
        .find(|other| other.name == name && editing != Some((other.kind, other.name.as_str())));
    let table = editing.map_or(kind, |(kind, _)| kind);
    if let Some(other) = taken {
        return refuse(
            false,
            match (other.kind == table, other.kind) {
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
                window.request_animation_frame();
            }
            Some((index, arriving.landing.clone(), arrival))
        });
        for (index, config) in configs.into_iter().enumerate() {
            rows.push(match open.filter(|_| editing == Some(index)) {
                Some(open) => self.open_row(open, window, cx),
                None => RunRow::Saved {
                    name: config.name.into(),
                    command: config.command.into(),
                },
            });
        }
        if editable {
            rows.push(match open.filter(|open| open.editing.is_none()) {
                Some(open) => self.open_row(open, window, cx),
                None => RunRow::Draft,
            });
        } else if self.projects.read(cx).untrusted(self.project) {
            rows.push(self.untrusted_row(cx));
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
    use std::{path::Path, sync::Arc};

    use gpui::{TestAppContext, VisualTestContext};
    use model::{
        GitBackend as _, Version,
        fixtures::{self, FakeGit, TARKKA, TARKKA_ROOT},
    };

    use super::*;
    use crate::settings::Place;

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
        let check = |name, command| check(name, command, RunKind::Local, None, &[]);
        assert_eq!(why(check(" ", "cargo run")), "Give it a name");
        assert_eq!(why(check("trace", "")), "Give it a command to run");
        let trimmed = check(" trace ", " cargo run ").unwrap();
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
        let adding = |name, kind| why(check(name, "x", kind, None, &all));
        assert_eq!(
            adding("docs", RunKind::Local),
            "There's already one called docs"
        );
        assert_eq!(
            adding("tarkka", RunKind::Local),
            "The project has one called tarkka"
        );
        assert_eq!(
            adding("trace", RunKind::Project),
            "You have a local one called trace"
        );

        let editing = |name, kind, edits| check(name, "x", kind, Some(edits), &all);
        let docs = (RunKind::Local, "docs");
        assert!(editing("docs", RunKind::Local, docs).is_ok());
        assert!(editing("trace", RunKind::Local, docs).is_err());
        assert!(
            editing("docs", RunKind::Project, docs).is_ok(),
            "moving it alone"
        );
        let tarkka = (RunKind::Project, "tarkka");
        assert!(editing("tarkka", RunKind::Local, tarkka).is_ok());
        assert_eq!(
            why(editing("trace", RunKind::Local, tarkka)),
            "You have a local one called trace"
        );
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

    /// Settings open on Run, `local` being the user's settings for tarkka, and the tables of
    /// both kinds.
    fn run_page<'a>(
        local: &str,
        cx: &'a mut TestAppContext,
    ) -> ([Entity<RunConfigsView>; 2], &'a mut VisualTestContext) {
        crate::test_support::init(cx);
        let projects = cx.new(|cx| fixtures::projects(cx));
        run_page_of(projects, local, cx)
    }

    /// [`run_page`] on the sample projects as `git` reads them.
    fn run_page_on<'a>(
        git: Arc<FakeGit>,
        local: &str,
        cx: &'a mut TestAppContext,
    ) -> ([Entity<RunConfigsView>; 2], &'a mut VisualTestContext) {
        crate::test_support::init(cx);
        let projects = cx.new(|_| fixtures::trusting(git));
        projects
            .update(cx, |projects, cx| projects.read_run_configs(TARKKA, cx))
            .detach();
        run_page_of(projects, local, cx)
    }

    fn run_page_of<'a>(
        projects: Entity<Projects>,
        local: &str,
        cx: &'a mut TestAppContext,
    ) -> ([Entity<RunConfigsView>; 2], &'a mut VisualTestContext) {
        cx.update(|cx| Settings::load_project(TARKKA.0, local, cx));
        let (settings, cx) = crate::test_support::settings_window(projects, cx);
        settings.update(cx, |view, cx| {
            view.jump_to_place(Place::Category(&super::super::CATEGORY), cx)
        });
        cx.run_until_parked();
        let tables = settings.read_with(cx, |settings, _| {
            RunKind::ALL.map(|kind| settings.run_configs_view(kind).unwrap())
        });
        (tables, cx)
    }

    fn names(view: &Entity<RunConfigsView>, cx: &mut VisualTestContext) -> Vec<String> {
        view.read_with(cx, |view, cx| {
            view.configs(cx)
                .into_iter()
                .map(|config| config.name)
                .collect()
        })
    }

    fn move_to(
        view: &Entity<RunConfigsView>,
        row: usize,
        kind: RunKind,
        cx: &mut VisualTestContext,
    ) {
        view.update_in(cx, |view, window, cx| {
            view.open(row, window, cx);
            view.save_as(kind, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }

    #[gpui::test]
    fn for_only_you_moves_a_project_configuration_to_yours_and_slides_it_there(
        cx: &mut TestAppContext,
    ) {
        let ([project, local], cx) = run_page(TRACE, cx);
        move_to(&project, 1, RunKind::Local, cx);
        assert_eq!(names(&project, cx), ["tarkka", "mocks"]);
        assert_eq!(names(&local, cx), ["trace", "demo"]);

        let arriving = |cx: &mut VisualTestContext| {
            local.read_with(cx, |local, _| {
                local.arriving.as_ref().map(|it| it.name.clone())
            })
        };
        assert_eq!(arriving(cx).as_deref(), Some("demo"));
        crate::test_support::run_frames(cx, RunTable::SLIDE / 2);
        let (from, to) = local.read_with(cx, |local, _| {
            let arriving = local.arriving.as_ref().unwrap();
            (
                arriving.from,
                arriving.landing.get().expect("its row is laid out"),
            )
        });
        assert!(
            from.origin.y < to.origin.y,
            "{from:?} slides down to {to:?}"
        );
        assert_eq!(from.size.width, to.size.width);
        crate::test_support::run_frames(cx, RunTable::SLIDE * 2);
        assert_eq!(arriving(cx), None, "it's landed");
    }

    #[gpui::test]
    fn for_everyone_moves_your_configuration_into_the_project_file(cx: &mut TestAppContext) {
        let ([project, local], cx) = run_page(TRACE, cx);
        move_to(&local, 0, RunKind::Project, cx);
        assert_eq!(names(&project, cx), ["tarkka", "demo", "mocks", "trace"]);
        assert_eq!(names(&local, cx), Vec::<String>::new());
        let written = project.read_with(cx, |view, cx| {
            let projects = view.projects.read(cx);
            projects
                .run_configs(TARKKA)
                .last()
                .map(|it| it.command.clone())
        });
        assert_eq!(written.as_deref(), Some("RUST_LOG=debug cargo run"));
    }

    #[gpui::test]
    fn a_renamed_project_configuration_keeps_its_table_in_the_file(cx: &mut TestAppContext) {
        let git = Arc::new(FakeGit::default());
        let (root, file) = (Path::new(TARKKA_ROOT), Path::new(PROJECT_FILE));
        let text =
            "[[run]]\n# The app\nname = \"tarkka\"\ncommand = \"cargo run\"\nfolder = \"app\"\n";
        git.write_file(root, file, text).unwrap();
        let ([project, _], cx) = run_page_on(git.clone(), "", cx);
        assert_eq!(names(&project, cx), ["tarkka"]);

        typed(&project, 0, ("app", "cargo run"), cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(names(&project, cx), ["app"]);
        let Version::Text(written) = git.read_file(root, file).unwrap() else {
            panic!("{PROJECT_FILE} isn't text");
        };
        for kept in ["# The app", "folder = \"app\""] {
            assert!(written.contains(kept), "{kept} is gone from:\n{written}");
        }
    }

    #[gpui::test]
    fn a_move_the_project_file_refuses_leaves_yours_as_they_were(cx: &mut TestAppContext) {
        let ([project, local], cx) = run_page(TRACE, cx);
        let projects = project.read_with(cx, |view, _| view.projects.clone());
        let untrust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, false, cx));
        cx.run_until_parked();
        drop(untrust);
        move_to(&local, 0, RunKind::Project, cx);
        assert_eq!(names(&local, cx), ["trace"]);
        assert_eq!(names(&project, cx), ["tarkka", "demo", "mocks"]);
        let refused = local.read_with(cx, |local, _| {
            local
                .open
                .as_ref()?
                .refused
                .as_ref()
                .map(|it| it.why.clone())
        });
        assert_eq!(
            refused.as_deref(),
            Some("Couldn't save .tarkka/project.toml")
        );
    }

    #[gpui::test]
    fn an_untrusted_projects_configurations_cant_be_changed_until_its_trusted(
        cx: &mut TestAppContext,
    ) {
        let ([project, _], cx) = run_page("", cx);
        let projects = project.read_with(cx, |view, _| view.projects.clone());
        let can_change = |cx: &mut VisualTestContext| {
            project.read_with(cx, |view, cx| view.can_change(RunKind::Project, cx))
        };
        assert!(can_change(cx));
        let untrust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, false, cx));
        cx.run_until_parked();
        drop(untrust);
        assert!(!can_change(cx));
        assert!(
            cx.debug_bounds("trust-project").is_some(),
            "the row offers trust"
        );
        let trust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, true, cx));
        cx.run_until_parked();
        drop(trust);
        assert!(can_change(cx));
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

    const TRACE_AND_DOCS: &str = "[[run]]\nname = \"trace\"\ncommand = \"RUST_LOG=debug cargo run\"\n\n[[run]]\nname = \"docs\"\ncommand = \"mdbook serve docs\"\n";

    fn load(local: &str, cx: &mut VisualTestContext) {
        cx.update(|_, cx| Settings::load_project(TARKKA.0, local, cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn an_open_row_saves_its_configuration_after_one_above_it_goes(cx: &mut TestAppContext) {
        let (view, cx) = local_window(TRACE_AND_DOCS, cx);
        typed(&view, 1, ("docs", "mdbook serve"), cx);
        load(&TRACE_AND_DOCS[TRACE.len() + 1..], cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(local(&view, cx), [pair("docs", "mdbook serve")]);
    }

    #[gpui::test]
    fn an_open_row_closes_when_its_configuration_goes(cx: &mut TestAppContext) {
        let (view, cx) = local_window(TRACE_AND_DOCS, cx);
        typed(&view, 0, ("trace", "echo changed"), cx);
        load(&TRACE_AND_DOCS[TRACE.len() + 1..], cx);
        assert!(view.read_with(cx, |view, _| view.open.is_none()));
        cx.simulate_keystrokes("enter");
        view.update(cx, |view, cx| view.delete(cx));
        assert_eq!(local(&view, cx), [pair("docs", "mdbook serve docs")]);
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
