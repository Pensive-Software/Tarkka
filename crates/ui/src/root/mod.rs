//! The view that fills each window: the title bar over the landing screen with no project open,
//! otherwise over the project, or over Settings in place of either, with the command palette over
//! them when Ctrl K opens it, or under the title bar as a menu.

mod making;
mod menus;
mod mock_mode;
#[cfg(feature = "mocks")]
mod mocks;
mod removal;
mod run_button;
mod screen;
mod terminal_button;
#[cfg(test)]
mod tests;
pub(crate) mod window;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use components::{Activity, Animate, Spinner, TitleBar, TitleBarProject, TrustDialog};
use gpui::{
    Animation, AnyElement, App, Context, Entity, FocusHandle, Focusable, MouseButton,
    PathPromptOptions, SharedString, Subscription, Task, Window, actions, div, prelude::*, svg,
};
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
use model::{Checkout, Claim, Desktop, Notice, Notices, Origin, ProjectId, Projects};
use screen::{Launch, Screen, ShownSettings};
use settings::Scope;
use theme::{ActiveTheme, Dp, Typeset, dp};
use window::open_beside;

use self::making::Made;
pub use window::open_window;

#[cfg(feature = "mocks")]
use crate::mock_browser::MockMode;
use crate::{
    control_notice::ControlNotice,
    focus_back::FocusBack,
    key_binding,
    notices::NoticeOverlay,
    palette::{Keyword, OPEN_ON, PaletteEvent, PaletteView, Tab, TitleMenu, scrim},
    popover::{self, Popover, PopoverHost},
    project::{ProjectView, TrustWanted},
    rail_gear::GearClicked,
    settings::{Place, SettingsEvent, SettingsView},
    shortcut::shortcut,
    ticking::Ticking,
    view_callback,
    window_frame::{draws_window_controls, window_frame},
};

actions!(
    tarkka,
    [
        OpenPalette,
        OpenActive,
        ClosePalette,
        OpenSettings,
        OpenFolder,
        SwitchBranch,
        ShowStashes,
        GoToLine,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        NotNow
    ]
);

/// Set on the window while the palette is open over a project, so Escape closes it wherever
/// focus is.
const PALETTE_OVERLAY: &str = "PaletteOverlay";

/// Set on the dialog that asks whether to trust the project's repository, so Escape answers Not
/// now.
const TRUST_PROMPT: &str = "TrustPrompt";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("secondary-k", OpenPalette, None, cx),
        key_binding("secondary-shift-k", OpenActive, None, cx),
        key_binding("secondary-,", OpenSettings, None, cx),
        key_binding("secondary-o", OpenFolder, None, cx),
        key_binding("secondary-b", SwitchBranch, None, cx),
        key_binding("ctrl-g", GoToLine, None, cx),
        key_binding("secondary-=", ZoomIn, None, cx),
        key_binding("secondary--", ZoomOut, None, cx),
        key_binding("secondary-0", ResetZoom, None, cx),
        key_binding("escape", ClosePalette, Some(PALETTE_OVERLAY), cx),
        key_binding("escape", NotNow, Some(TRUST_PROMPT), cx),
    ]);
}

/// The Run button, as the control its notices are about.
#[derive(Clone, Copy, PartialEq)]
struct RunControl;

/// The title bar button whose menu is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonMenu {
    Terminals,
    Run,
}

type Act = dyn FnOnce(&mut Tarkka, &mut Window, &mut Context<Tarkka>);

/// Something asked of a repository that has to be trusted first.
struct AwaitingTrust {
    project: ProjectId,
    act: Box<Act>,
}

pub struct Tarkka {
    projects: Entity<Projects>,
    screen: Screen,
    palette: Entity<PaletteView>,
    /// Shown in place of the project or the landing screen while open.
    settings: Option<ShownSettings>,
    notices: Entity<NoticeOverlay>,
    run_notice: ControlNotice<RunControl>,
    /// Redraws the window each second while the Run button shows a run going.
    run_clock: Ticking,
    /// The Terminal button's menu or the Run button's picker.
    button_menu: Popover<ButtonMenu>,
    made_notice: ControlNotice<Made>,
    /// New repositories this window asked for, until Git has made them.
    creating: Vec<PathBuf>,
    /// The title bar's claims on how clones and new repositories went, while the window is
    /// active.
    made_claims: Vec<Claim>,
    /// The trust dialog's, so Escape reaches it and typing doesn't reach the project behind.
    trust_focus: FocusHandle,
    /// What the trust dialog gives the focus back to once it stops asking.
    trust_back: Option<FocusBack>,
    /// What to do once the project's repository is trusted, while the trust dialog asks.
    awaiting_trust: Option<AwaitingTrust>,
    /// Set while the window shows the mock browser, or a mock opened from it.
    #[cfg(feature = "mocks")]
    mocks: Option<MockMode>,
    /// Set once the first window stops launching, so what it shows then fades in.
    fades_in: bool,
    focus_handle: FocusHandle,
    _subscription: Subscription,
}

/// How long the first window waits before it shows a spinner.
const SLOW_LAUNCH: Duration = Duration::from_millis(300);
/// Half the landing screen's logo.
const LAUNCH_SPINNER: Dp = dp(32.);
/// How long the first window's content and spinner take to fade in.
const FADE_IN: Duration = Duration::from_millis(150);

impl Tarkka {
    /// A window on `project`, or the landing screen when it's `None`.
    pub fn new(
        projects: Entity<Projects>,
        project: Option<ProjectId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut tarkka = Self::blank(projects, window, cx);
        match project {
            None => tarkka.open_palette(None, window, cx),
            Some(project) => tarkka.show_project(project, window, cx),
        }
        tarkka
    }

    /// The first window, blank until `opening` resolves and then on the worktree it names, or on
    /// the landing screen when it names none.
    pub fn launching(
        projects: Entity<Projects>,
        opening: Task<Option<(ProjectId, PathBuf)>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut tarkka = Self::blank(projects, window, cx);
        tarkka.screen = Screen::Launching(Launch::Waiting);
        window.focus(&tarkka.focus_handle, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW_LAUNCH).await;
            this.update(cx, |this, cx| {
                if let Screen::Launching(launch @ Launch::Waiting) = &mut this.screen {
                    *launch = Launch::Slow;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let opened = opening.await;
            this.update_in(cx, |this, window, cx| {
                if !matches!(this.screen, Screen::Launching(_)) {
                    return;
                }
                match opened {
                    Some((project, worktree)) => this.show_worktree(project, worktree, window, cx),
                    None => this.open_palette(None, window, cx),
                }
            })
            .ok();
        })
        .detach();
        tarkka
    }

    /// A window that shows nothing yet.
    fn blank(projects: Entity<Projects>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(test)]
        crate::test_support::check_whole_window();
        let palette = cx.new(|cx| PaletteView::new(projects.clone(), cx));
        let notices = cx.new(|cx| NoticeOverlay::new(window, cx));
        cx.observe(&notices, |_, _, cx| cx.notify()).detach();
        let subscription = cx.subscribe_in(&palette, window, Self::on_palette_event);
        // The list of trusted repositories can arrive after the project shows.
        cx.observe_in(&projects, window, |tarkka, _, window, cx| {
            tarkka.leave_deleted_worktree(window, cx);
            tarkka.focus_trust_dialog(window, cx);
            tarkka.act_once_trusted(window, cx)
        })
        .detach();
        cx.subscribe(&projects, Self::made).detach();
        cx.on_focus_lost(window, Self::catch_lost_focus).detach();
        Self {
            projects,
            screen: Screen::Landing,
            palette,
            settings: None,
            notices,
            run_notice: ControlNotice::default(),
            run_clock: Ticking::default(),
            button_menu: Popover::default(),
            made_notice: ControlNotice::default(),
            creating: Vec::new(),
            made_claims: Vec::new(),
            trust_focus: cx.focus_handle(),
            trust_back: None,
            awaiting_trust: None,
            #[cfg(feature = "mocks")]
            mocks: None,
            fades_in: false,
            focus_handle: cx.focus_handle(),
            _subscription: subscription,
        }
    }

    /// Ends the wait at launch, so what it opens no longer replaces what the window shows.
    fn land(&mut self) {
        if let Screen::Launching(_) = self.screen {
            self.screen = Screen::Landing;
            self.fades_in = true;
        }
    }

    /// Shows Settings in place of the project or the landing screen.
    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_mocks(cx);
        self.land();
        // Settings takes the place of a palette open over the project, and gives the focus back
        // to what the palette would have.
        let back = (self.screen.close_palette()).unwrap_or_else(|| FocusBack::remember(window, cx));
        let view = match &self.settings {
            Some(settings) => settings.view.clone(),
            None => {
                let project = self.project_id().and_then(|id| {
                    let project = self.projects.read(cx).project(id)?;
                    Some((id.0, project.name.clone()))
                });
                let view = cx.new(|cx| SettingsView::new(project, self.projects.clone(), cx));
                let closed =
                    cx.subscribe_in(&view, window, |tarkka, _, event, window, cx| match event {
                        SettingsEvent::Close => tarkka.close_settings(window, cx),
                        SettingsEvent::AskTrust => tarkka.ask_trust(window, cx),
                    });
                let gear = cx.subscribe_in(&view, window, Self::use_gear);
                self.settings = Some(ShownSettings {
                    view: view.clone(),
                    back,
                    _subscriptions: [closed, gear],
                });
                view
            }
        };
        window.focus(&view.focus_handle(cx), cx);
        cx.notify();
    }

    /// Shows Settings at `place`.
    pub(crate) fn open_settings_at(
        &mut self,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(window, cx);
        if let Some(settings) = &self.settings {
            settings
                .view
                .update(cx, |view, cx| view.jump_to_place(place, cx));
        }
    }

    /// Opens Settings, or closes it when it's open. `new_window` opens it in a window of its own.
    fn use_gear<V>(
        &mut self,
        _: &Entity<V>,
        gear: &GearClicked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if gear.new_window {
            let worktree = self
                .shown_worktree(cx)
                .map(|(_, worktree)| worktree.to_path_buf());
            let projects = self.projects.clone();
            open_beside(window, projects, self.project_id(), worktree, true, cx);
        } else if self.settings.is_some() {
            self.close_settings(window, cx);
        } else {
            self.open_settings(window, cx);
        }
    }

    /// Back to the project, or to the landing screen and its palette.
    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.settings.take().map(|settings| settings.back);
        let given = self.asking_trust(cx).is_none()
            && self.screen.project().is_some()
            && back.is_some_and(|back| back.give_back(window, cx));
        if !given {
            self.focus_content(window, cx);
        }
        cx.notify();
    }

    #[cfg(feature = "mocks")]
    pub(crate) fn settings_view(&self) -> Option<Entity<SettingsView>> {
        Some(self.settings.as_ref()?.view.clone())
    }

    pub(crate) fn project_view(&self) -> Option<Entity<ProjectView>> {
        Some(self.screen.project()?.view.clone())
    }

    fn project_id(&self) -> Option<ProjectId> {
        self.screen.project().map(|shown| shown.id)
    }

    /// The settings this window reads, its project's.
    fn scope(&self) -> Scope {
        self.project_id()
            .map_or(Scope::Everywhere, |id| Scope::Project(id.0))
    }

    /// Whether the palette is open over a project. The landing screen shows it in place of one.
    fn palette_open(&self) -> bool {
        self.screen
            .project()
            .is_some_and(|shown| shown.palette.is_some())
    }

    /// Opens the palette on `tab`, or on the tab the `palette.open_on` setting names. On the
    /// landing screen it's already open, so this starts over, and Settings closes to show it.
    /// While the trust dialog asks, it waits for an answer.
    pub fn open_palette(&mut self, tab: Option<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking_trust(cx).is_some() {
            return;
        }
        self.land();
        let overlay = self.screen.project().is_some();
        if !overlay {
            self.settings = None;
        }
        let tab = tab.unwrap_or_else(|| OPEN_ON.get(window, cx));
        let shown = self.shown_worktree(cx);
        let shown = shown.map(|(project, worktree)| (project, worktree.to_path_buf()));
        let main_view = self
            .project_view()
            .map(|view| view.read(cx).main_view().read(cx));
        let open_file = main_view.and_then(|main_view| {
            let open = main_view.selected_uncommitted();
            open.map(Path::to_path_buf)
        });
        let editor = main_view.map(|main_view| main_view.editor().downgrade());
        self.palette.update(cx, |palette, cx| {
            palette.reset(shown, editor, tab, overlay, cx);
            palette.set_open_file(open_file);
        });
        self.show_palette(window, cx);
    }

    /// Shows the palette as it was last, over the project if there's one, and focuses it.
    fn show_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shown) = self.screen.project_mut() {
            (shown.palette).get_or_insert_with(|| FocusBack::remember(window, cx));
        }
        window.focus(&self.palette.focus_handle(cx), cx);
        cx.notify();
    }

    /// Opens the palette narrowed to `keyword`, as Ctrl B does.
    fn open_palette_scoped(
        &mut self,
        keyword: Keyword,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_palette(None, window, cx);
        self.palette
            .update(cx, |palette, cx| palette.set_keyword(Some(keyword), cx));
    }

    /// Shows `project`'s main worktree.
    fn show_project(&mut self, project: ProjectId, window: &mut Window, cx: &mut Context<Self>) {
        let projects = self.projects.read(cx);
        let Some(root) = projects
            .project(project)
            .map(|it| it.repository.root.clone())
        else {
            return;
        };
        self.show_worktree(project, root, window, cx);
    }

    /// Shows `project`'s worktree at `worktree`, with a fresh view unless it's the one already
    /// shown. The fresh view keeps the shown view's panel width, and its panel too when it's
    /// another worktree of the same project.
    fn show_worktree(
        &mut self,
        project: ProjectId,
        worktree: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_mocks(cx);
        self.land();
        self.settings = None;
        if self.shown_worktree(cx) != Some((project, &worktree)) {
            let projects = self.projects.clone();
            let new_project = self.project_id() != Some(project);
            let (width, panel) = match self.screen.project() {
                Some(shown) => {
                    let shown = shown.view.read(cx);
                    (
                        Some(shown.panel_width(cx)),
                        (!new_project).then(|| shown.panel(cx)),
                    )
                }
                None => (None, None),
            };
            let view = cx.new(|cx| {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the window builds the view of each project it shows"
                )]
                let mut view = ProjectView::new(projects, project, worktree.clone(), window, cx);
                if let Some(width) = width {
                    view.set_panel_width(width, cx);
                }
                if let Some(panel) = panel {
                    view.show_panel(panel, cx);
                }
                view
            });
            let gear = cx.subscribe_in(&view, window, Self::use_gear);
            let asked_in = worktree.clone();
            let trust = cx.subscribe_in(
                &view,
                window,
                move |this, _, wanted: &TrustWanted, window, cx| {
                    this.trust_wanted(project, asked_in.clone(), wanted.clone(), window, cx)
                },
            );
            self.projects.update(cx, |projects, cx| {
                if new_project {
                    projects.read_run_configs(project, cx).detach();
                    projects.read_themes(project, cx).detach();
                }
                projects.shown(project, worktree, cx);
            });
            self.screen.show(project, view, [gear, trust]);
            self.scope().show_in(window, cx);
        }
        if let Some(shown) = self.screen.project() {
            window.focus(&shown.view.focus_handle(cx), cx);
        }
        self.focus_trust_dialog(window, cx);
        cx.notify();
    }

    /// The project the trust dialog asks about: the one shown, when its repository isn't
    /// trusted and the dialog wasn't answered Not now. It waits while Settings or a mock covers
    /// the project.
    fn asking_trust(&self, cx: &App) -> Option<ProjectId> {
        if self.in_mocks() {
            return None;
        }
        let shown = self.screen.project().filter(|_| self.settings.is_none())?;
        let untrusted = self.projects.read(cx).untrusted(shown.id);
        (untrusted && !shown.not_now).then_some(shown.id)
    }

    /// Moves focus to the trust dialog while it asks, so nothing typed reaches the project, and
    /// gives it back once the dialog stops asking. Trusting takes a while, since Git keeps a trust
    /// key first.
    fn focus_trust_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking_trust(cx).is_some() {
            if !self.trust_focus.contains_focused(window, cx) {
                (self.trust_back).get_or_insert_with(|| FocusBack::remember(window, cx));
                window.focus(&self.trust_focus, cx);
                cx.notify();
            }
        } else if self.trust_back.is_some() || self.trust_focus.is_focused(window) {
            let back = self.trust_back.take();
            self.give_focus_back(back, window, cx);
            cx.notify();
        }
    }

    /// Opens the trust dialog again after Not now, as the Restricted crumb, Run and Settings' Run
    /// page do, closing Settings to show it.
    fn ask_trust(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The dialog takes the place of Settings, and gives the focus back to what Settings would
        // have.
        if let Some(settings) = self.settings.take() {
            self.trust_back = Some(settings.back);
        }
        if let Some(shown) = self.screen.project_mut() {
            shown.not_now = false;
        }
        self.focus_trust_dialog(window, cx);
        cx.notify();
    }

    /// Asks for trust in `project`'s repository, then does `act` once it's trusted. Not now, or
    /// showing another project, forgets it.
    fn ask_trust_to(
        &mut self,
        project: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let act = Box::new(act);
        self.awaiting_trust = Some(AwaitingTrust { project, act });
        self.ask_trust(window, cx);
    }

    /// Asks for trust for what the view of `worktree` wants, which it does once the worktree is
    /// read again. A failed read is reported, and drops it.
    fn trust_wanted(
        &mut self,
        project: ProjectId,
        worktree: PathBuf,
        wanted: TrustWanted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask_trust_to(project, window, cx, move |this, window, cx| {
            let read = (this.projects).update(cx, |projects, cx| projects.catch_up(worktree, cx));
            cx.spawn_in(window, async move |_, cx| {
                if read.await.is_ok() {
                    cx.update(|window, cx| wanted.act(window, cx)).ok();
                }
            })
            .detach();
        });
    }

    /// Does what waited for trust, if the project shown is now trusted.
    fn act_once_trusted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.project_id();
        let waiting = (self.awaiting_trust.take()).filter(|it| shown == Some(it.project));
        match waiting {
            Some(it) if self.projects.read(cx).trusts(it.project) == Some(true) => {
                (it.act)(self, window, cx)
            }
            waiting => self.awaiting_trust = waiting,
        }
    }

    /// Trusts the shown project's repository, or leaves it restricted until the window next
    /// opens it.
    fn answer_trust(&mut self, trusted: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.asking_trust(cx) else {
            return;
        };
        if trusted {
            self.projects
                .update(cx, |projects, cx| projects.set_trust(project, true, cx))
                .detach();
        } else if let Some(shown) = self.screen.project_mut() {
            shown.not_now = true;
            self.awaiting_trust = None;
        }
        self.focus_trust_dialog(window, cx);
        cx.notify();
    }

    /// The trust dialog over the project, on the palette's scrim. A click on the scrim doesn't
    /// answer it.
    fn trust_dialog(&self, project: ProjectId, cx: &Context<Self>) -> AnyElement {
        let path = self
            .projects
            .read(cx)
            .project(project)
            .map(|project| Desktop::global(cx).shown(&project.repository.root))
            .unwrap_or_default();
        div()
            .id("trust-scrim")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(scrim(self.scope(), cx))
            .key_context(TRUST_PROMPT)
            .track_focus(&self.trust_focus)
            .on_action(
                cx.listener(|tarkka, _: &NotNow, window, cx| {
                    tarkka.answer_trust(false, window, cx)
                }),
            )
            .child(
                TrustDialog::new("trust-dialog", path)
                    .not_now_keys(shortcut(&NotNow, cx))
                    .on_trust(view_callback(cx, |this: &mut Self, window, cx| {
                        this.answer_trust(true, window, cx)
                    }))
                    .on_not_now(view_callback(cx, |this: &mut Self, window, cx| {
                        this.answer_trust(false, window, cx)
                    })),
            )
            .into_any_element()
    }

    /// Asks for a folder with the system's dialog, its button saying `prompt`. Nothing comes back
    /// when the dialog is dismissed, or fails, which is reported.
    fn ask_for_folder(&self, prompt: &str, cx: &mut Context<Self>) -> Task<Option<PathBuf>> {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.to_string().into()),
        });
        cx.spawn(async move |_, cx| match picked.await {
            Ok(Ok(paths)) => paths.and_then(|paths| paths.into_iter().next()),
            Ok(Err(error)) => {
                let notice = Notice::failed("Couldn't ask for a folder", Origin::Ui, &error);
                cx.update(|cx| Notices::post(notice, cx));
                None
            }
            // The dialog went away without an answer.
            Err(_) => None,
        })
    }

    /// Asks for a folder, then shows the worktree it's in. A folder outside any repository leaves
    /// the window as it was, and Projects reports why.
    fn open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.ask_for_folder("Open", cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = picked.await else {
                return;
            };
            let Ok(opened) = this.update(cx, |this, cx| {
                this.projects
                    .update(cx, |projects, cx| projects.open(path.clone(), cx))
            }) else {
                return;
            };
            if let Ok(project) = opened.await {
                this.update_in(cx, |this, window, cx| {
                    let worktree = this
                        .projects
                        .read(cx)
                        .project(project)
                        .map(|it| it.repository.worktree_containing(&path).to_path_buf());
                    if let Some(worktree) = worktree {
                        this.show_worktree(project, worktree, window, cx);
                    }
                    this.close_palette(window, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Closes the palette over the project. The focus goes back to what had it before it opened,
    /// or to what the window shows when that's no longer drawn there.
    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen.project().is_none() {
            return;
        }
        let back = self.screen.close_palette();
        self.give_focus_back(back, window, cx);
        cx.notify();
    }

    /// Closes the palette, then has the project shown do `act`.
    fn close_palette_for(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    ) {
        self.close_palette(window, cx);
        if let Some(view) = self.project_view() {
            view.update(cx, |view, cx| act(view, window, cx));
        }
    }

    /// Gives the focus back to what `back` remembers, while the window draws it in what it shows,
    /// or else focuses what it shows.
    fn give_focus_back(
        &mut self,
        back: Option<FocusBack>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let content = self.content_focus(cx);
        let given = match (back, content) {
            (Some(back), Some(content)) if self.asking_trust(cx).is_none() => {
                back.give_back_within(&content, window, cx)
            }
            _ => false,
        };
        if !given {
            self.focus_content(window, cx);
        }
    }

    /// Focuses what the window shows when the focus is left on nothing drawn, as when what
    /// Settings gave it back to went while Settings hid it. A listener that ran first may have
    /// placed it already, such as the main view's after its halves joined.
    fn catch_lost_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placed = window
            .focused(cx)
            .is_some_and(|focus| self.focus_handle.contains(&focus, window));
        if !placed && self.is_window_root(window, cx) {
            self.focus_content(window, cx);
        }
    }

    /// Focuses what the window shows: Settings, the project, or the landing screen's palette.
    fn focus_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking_trust(cx).is_some() {
            return self.focus_trust_dialog(window, cx);
        }
        match self.content_focus(cx) {
            Some(content) => window.focus(&content, cx),
            None => self.open_palette(None, window, cx),
        }
    }

    /// The focus of Settings or the project, whichever the window shows.
    fn content_focus(&self, cx: &App) -> Option<FocusHandle> {
        match (&self.settings, &self.screen) {
            (Some(settings), _) => Some(settings.view.focus_handle(cx)),
            (None, Screen::Project(shown)) => Some(shown.view.focus_handle(cx)),
            (None, Screen::Launching(_) | Screen::Landing) => None,
        }
    }

    fn on_palette_event(
        &mut self,
        _: &Entity<PaletteView>,
        event: &PaletteEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *event {
            PaletteEvent::Open {
                project,
                ref worktree,
                new_window: true,
            } => {
                let worktree = worktree.clone();
                open_beside(
                    window,
                    self.projects.clone(),
                    Some(project),
                    worktree,
                    false,
                    cx,
                );
                self.close_palette(window, cx);
            }
            PaletteEvent::Open {
                project,
                ref worktree,
                ..
            } => {
                match worktree {
                    Some(worktree) => self.show_worktree(project, worktree.clone(), window, cx),
                    None => self.show_project(project, window, cx),
                }
                self.close_palette(window, cx);
            }
            PaletteEvent::OpenSettings { at } => match at {
                Some(place) => self.open_settings_at(place, window, cx),
                None => self.open_settings(window, cx),
            },
            PaletteEvent::MakeRepository(ref request) => {
                self.make_repository(request.clone(), window, cx)
            }
            PaletteEvent::OpenFolder => {
                self.close_palette(window, cx);
                self.open_folder(window, cx);
            }
            PaletteEvent::CheckOut {
                project,
                ref checkout,
            } => self.check_out(project, checkout.clone(), window, cx),
            PaletteEvent::AddWorktree {
                project,
                ref folder,
                ref checkout,
                new_window,
            } => {
                let (folder, checkout) = (folder.clone(), checkout.clone());
                self.add_worktree(project, folder, checkout, new_window, window, cx)
            }
            PaletteEvent::Merge {
                project,
                ref branch,
            } => {
                let branch = branch.clone();
                self.in_worktree_shown(project, window, cx, |view, _, cx| view.merge(branch, cx))
            }
            PaletteEvent::AbortMerge => {
                self.close_palette_for(window, cx, |view, _, cx| view.abort(cx))
            }
            PaletteEvent::Commit => {
                self.close_palette_for(window, cx, ProjectView::focus_commit_message)
            }
            PaletteEvent::Amend => self.close_palette_for(window, cx, ProjectView::start_amend),
            PaletteEvent::UndoCommit => {
                self.close_palette_for(window, cx, ProjectView::undo_last_commit)
            }
            PaletteEvent::NewFile => {
                self.close_palette(window, cx);
                if let Some(view) = self.project_view() {
                    view.update(cx, |view, cx| view.new_file(window, cx));
                }
            }
            PaletteEvent::GoToLine(line) => {
                self.close_palette_for(window, cx, |view, window, cx| {
                    view.go_to_line(line, window, cx)
                })
            }
            PaletteEvent::Sync(control) => {
                self.close_palette_for(window, cx, |view, _, cx| view.sync(control, cx))
            }
            PaletteEvent::Stash => self.close_palette_for(window, cx, |view, _, cx| view.stash(cx)),
            PaletteEvent::Stashed(verb, ref sha) => {
                let sha = sha.clone();
                self.close_palette_for(window, cx, |view, _, cx| view.use_stash(verb, sha, cx))
            }
            PaletteEvent::Discard(ref path) => {
                let path = path.clone();
                self.close_palette_for(window, cx, |view, _, cx| match path {
                    Some(path) => view.discard(vec![path], cx),
                    None => view.discard_all(cx),
                })
            }
            PaletteEvent::Delete(ref deletion, loss) => {
                self.delete(deletion.clone(), loss, window, cx)
            }
            PaletteEvent::Dismiss => self.close_palette(window, cx),
        }
    }

    /// Checks out a branch in the worktree shown, or in `project`'s main worktree, which it shows,
    /// when another project is shown.
    fn check_out(
        &mut self,
        project: ProjectId,
        checkout: Checkout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_worktree_shown(project, window, cx, |view, _, cx| {
            view.check_out(checkout, cx)
        });
    }

    /// Closes the palette and runs `change` on the worktree shown, or on `project`'s main worktree,
    /// which it shows, when another project is shown.
    fn in_worktree_shown(
        &mut self,
        project: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ProjectView, &mut Window, &mut Context<ProjectView>),
    ) {
        match self.shown_worktree(cx) {
            Some((shown, worktree)) if shown == project => {
                let worktree = worktree.to_path_buf();
                self.show_worktree(project, worktree, window, cx);
            }
            _ => self.show_project(project, window, cx),
        }
        self.close_palette_for(window, cx, change);
    }

    /// Checks out a branch in a new worktree of `project` at `folder`, a new branch starting where
    /// the worktree shown is, then shows it here or in a new window. An untrusted repository asks
    /// for trust first, since Git runs its hooks.
    fn add_worktree(
        &mut self,
        project: ProjectId,
        folder: PathBuf,
        checkout: Checkout,
        new_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
        let projects = self.projects.read(cx);
        if projects.trusts(project) != Some(true) {
            self.ask_trust_to(project, window, cx, move |this, window, cx| {
                this.add_worktree(project, folder, checkout, new_window, window, cx)
            });
            return;
        }
        let Some(from) = self.worktree_for_git(project, cx) else {
            return;
        };
        let added = self.projects.update(cx, |projects, cx| {
            projects.add_worktree(project, &from, folder, checkout, cx)
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(added) = added.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| match new_window {
                true => open_beside(
                    window,
                    this.projects.clone(),
                    Some(project),
                    Some(added),
                    false,
                    cx,
                ),
                false => this.show_worktree(project, added, window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Whether this is the window's own view rather than one inside a mock.
    fn is_window_root(&self, window: &Window, cx: &Context<Self>) -> bool {
        window.root::<Self>().flatten() == Some(cx.entity())
    }

    fn shown_worktree<'a>(&self, cx: &'a App) -> Option<(ProjectId, &'a Path)> {
        let shown = self.screen.project()?;
        Some((shown.id, shown.view.read(cx).worktree()))
    }

    /// The branch checked out in the worktree shown, which the title bar names.
    fn shown_branch(&self, cx: &App) -> Option<SharedString> {
        let (project, worktree) = self.shown_worktree(cx)?;
        self.projects.read(cx).branch(project, worktree).cloned()
    }

    /// What the shown worktree's language servers are busy with, such as starting or indexing.
    fn server_activity(&self, cx: &App) -> Option<Activity> {
        let (_, worktree) = self.shown_worktree(cx)?;
        let work = self.projects.read(cx).language_server_work(worktree)?;
        let activity = match work.fraction {
            Some(fraction) => Activity::progress("language-servers", fraction),
            None => Activity::unknown("language-servers"),
        };
        Some(activity.label(work.label))
    }

    fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> TitleBar {
        let projects = self.projects.read(cx);
        let project = self.project_id().and_then(|id| {
            let project = projects.project(id)?;
            Some(TitleBarProject {
                initial: project.initial(),
                name: project.name.clone(),
                branch: self.shown_branch(cx),
                worktrees: project.repository.worktrees.len(),
            })
        });
        let has_project = project.is_some();
        let open = |menu: TitleMenu| {
            view_callback(cx, move |this: &mut Self, window, cx| {
                this.open_menu(menu, window, cx)
            })
        };
        let (errors, warnings, list_open) = self.notices.read(cx).badge(cx);
        let settings_open = self.settings.is_some();
        let title_bar = TitleBar::new(project)
            // A clone is what the user is waiting on, so it shows over the servers' work.
            .when_some(
                self.made_activity(cx).or_else(|| self.server_activity(cx)),
                TitleBar::activity,
            )
            .controls(draws_window_controls(window))
            .notices(errors, warnings, list_open)
            .errors_reported(self.notices.read(cx).errors_reported(cx))
            .on_notices(view_callback(cx, |this: &mut Self, _, cx| {
                this.notices.update(cx, NoticeOverlay::toggle_list)
            }))
            .settings_open(settings_open);
        let Some(shown) = self.screen.project().filter(|_| has_project) else {
            return title_bar;
        };
        let restricted =
            self.projects.read(cx).untrusted(shown.id) && self.asking_trust(cx).is_none();
        let title_bar = title_bar
            .when_some(self.terminal_button(shown, cx), TitleBar::terminal)
            .run(self.run_button(shown, cx))
            .restricted(restricted)
            .on_restricted(view_callback(cx, |this: &mut Self, window, cx| {
                this.ask_trust(window, cx)
            }));
        if settings_open {
            let back = view_callback(cx, |this: &mut Self, window, cx| {
                this.close_settings(window, cx)
            });
            return title_bar.on_project(back);
        }
        title_bar
            .on_project(open(TitleMenu::Project))
            .on_branch(open(TitleMenu::Branch))
            .on_worktrees(open(TitleMenu::Worktrees))
            .when_some(self.open_title_menu(cx), |title_bar, crumb| {
                title_bar.menu(crumb, self.palette.clone())
            })
    }

    /// The palette at a fixed height, so centering it keeps the search field still as results
    /// change.
    fn palette_slot(&self) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .h(PALETTE_HEIGHT)
            .debug_selector(|| "palette".into())
            .child(self.palette.clone())
    }

    fn launch_spinner(&self) -> impl IntoElement {
        div()
            .debug_selector(|| "launch-spinner".into())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(fade_in(
                div().child(Spinner::new("launch-spinner").exact_size(LAUNCH_SPINNER)),
                "launch-spinner-fade",
            ))
    }

    fn landing(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let density = cx.density();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .py_8()
            .child(
                svg()
                    .path("logo.svg")
                    .size(dp(64.))
                    .flex_none()
                    .mb_2()
                    .text_color(theme.colors.text_strong),
            )
            .child(self.palette_slot())
            .child(
                div()
                    .flex_none()
                    .typeset(density.small)
                    .text_color(theme.colors.text_faint)
                    .children(shortcut(&OpenPalette, cx).map(|keys| {
                        format!("{keys} brings this palette back from anywhere in Tarkka")
                    })),
            )
    }
}

/// `element` fading in from clear the first time it draws.
fn fade_in<E: Styled + IntoElement + 'static>(element: E, id: &'static str) -> impl IntoElement {
    element.animate(id, Animation::new(FADE_IN), |element, delta| {
        element.opacity(delta)
    })
}

/// The palette's height. A shorter window shrinks it.
const PALETTE_HEIGHT: Dp = dp(480.);

impl Render for Tarkka {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Settings and the theme follow this window's project.
        let scope = self.scope();
        scope.show_in(window, cx);
        theme::install(scope, cx);
        window.set_rem_size(theme::rem_size(window, cx));
        self.keep_run_time(cx);
        let mut project_drawn = false;
        let screen = match self.mock_screen(window, cx) {
            Some(mocks) => {
                self.made_claims.clear();
                mocks
            }
            None => {
                self.claim_made(window, cx);
                let title_bar = self.title_bar(window, cx);
                let content = match (&self.settings, &self.screen) {
                    (Some(settings), _) => settings.view.clone().into_any_element(),
                    (None, Screen::Launching(Launch::Waiting)) => div().into_any_element(),
                    (None, Screen::Launching(Launch::Slow)) => {
                        self.launch_spinner().into_any_element()
                    }
                    (None, Screen::Landing) => self.landing(cx).into_any_element(),
                    (None, Screen::Project(shown)) => {
                        project_drawn = true;
                        shown.view.clone().into_any_element()
                    }
                };
                let content = div().flex().flex_col().flex_1().min_h_0().child(content);
                let content = if self.fades_in {
                    fade_in(content, "launched").into_any_element()
                } else {
                    content.into_any_element()
                };
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(title_bar)
                    .child(content)
                    .into_any_element()
            }
        };
        // A project the frame doesn't draw claims nothing.
        if !project_drawn && let Some(shown) = self.screen.project() {
            shown.view.update(cx, ProjectView::release_claims);
        }
        let trust_dialog = self
            .asking_trust(cx)
            .map(|project| self.trust_dialog(project, cx));
        let menu = self.open_title_menu(cx);
        let theme = cx.theme();
        let root = div()
            .id("tarkka")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .track_focus(&self.focus_handle)
            // A click on nothing that takes the focus, such as the title bar or the landing
            // screen around the palette, leaves it where it was, so what was typed in keeps its
            // keys.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_action(popover::close_on_escape(cx))
            .bg(theme.colors.surface_app)
            .text_color(theme.colors.text)
            .font_family(theme.fonts.ui.clone())
            .on_action(cx.listener(|tarkka, _: &OpenPalette, window, cx| {
                tarkka.open_palette(None, window, cx)
            }))
            .on_action(cx.listener(|tarkka, _: &OpenActive, window, cx| {
                tarkka.open_palette(Some(Tab::Active), window, cx)
            }))
            .on_action(
                cx.listener(|tarkka, _: &ClosePalette, window, cx| {
                    tarkka.close_palette(window, cx)
                }),
            )
            .on_action(
                cx.listener(|tarkka, _: &OpenSettings, window, cx| {
                    tarkka.open_settings(window, cx)
                }),
            )
            .on_action(
                cx.listener(|tarkka, _: &OpenFolder, window, cx| tarkka.open_folder(window, cx)),
            )
            .on_action(cx.listener(|tarkka, _: &ShowStashes, window, cx| {
                tarkka.open_palette_scoped(Keyword::Stash, window, cx)
            }))
            .on_action(cx.listener(|tarkka, _: &SwitchBranch, window, cx| {
                tarkka.open_palette_scoped(Keyword::Branch, window, cx)
            }))
            .on_action(cx.listener(|tarkka, _: &GoToLine, window, cx| {
                tarkka.open_palette_scoped(Keyword::Line, window, cx)
            }))
            .on_action(|_: &ZoomIn, _, cx| theme::step_zoom(1, cx))
            .on_action(|_: &ZoomOut, _, cx| theme::step_zoom(-1, cx))
            .on_action(|_: &ResetZoom, _, cx| theme::reset_zoom(cx))
            .child(screen)
            .child(self.notices.clone())
            .when(self.palette_open(), |root| {
                root.key_context(PALETTE_OVERLAY)
            })
            // A menu is drawn by the title bar, under the part of it that was clicked.
            .when(self.palette_open() && menu.is_none(), |root| {
                root.child(
                    div()
                        .id("scrim")
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|tarkka, _, window, cx| tarkka.close_palette(window, cx)),
                        )
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .py_16()
                        .bg(scrim(self.scope(), cx))
                        .child(self.palette_slot()),
                )
            });
        let root = Self::on_view_mocks(root.children(trust_dialog), cx);
        // A window shown inside a mock leaves the frame to the real one.
        if self.is_window_root(window, cx) {
            window_frame(root.into_any_element(), window, cx)
        } else {
            root.into_any_element()
        }
    }
}

impl Focusable for Tarkka {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PopoverHost<ButtonMenu> for Tarkka {
    fn popover(&mut self) -> &mut Popover<ButtonMenu> {
        &mut self.button_menu
    }
}
