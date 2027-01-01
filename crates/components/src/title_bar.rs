//! The title bar Tarkka draws: project › branch and the worktree count on the left, each opening
//! a menu under it, and background work, language servers' items, the Update button, the notice
//! badge, the Terminal and Run buttons and the window controls, with the empty space dragging the
//! window.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, Div, ElementId, Entity, MouseButton, Pixels, Point, SharedString,
    Stateful, Window, WindowControlArea, anchored, deferred, div, ease_out_quint, point,
    prelude::*, px,
};
use theme::{ActiveTheme, Density, Dp, HAIRLINE, IconSize, Typeset, dp, faded};

use crate::{
    Animate, Breadcrumb, Callback, DrawnApart as _, Icon, IconButton, IconName, RunButton,
    ServerItems, Tone, UpdateButton, callback,
    menu::OpensMenu as _,
    tooltip::text_tooltip,
    transition::{mix, transition},
};

/// How long the badge's pulse at a new error takes to fade.
const PULSE: Duration = Duration::from_millis(400);
/// How strong the pulse starts, as the error hue's opacity.
const PULSE_STRENGTH: f32 = 0.35;

/// Room left of the crumbs for the macOS window buttons.
const TRAFFIC_LIGHTS_WIDTH: Dp = dp(76.);
/// The project's tile, which lines up with the rail's icons below it.
const TILE: Dp = dp(20.);
/// Inside a crumb, either side of what it holds.
const CRUMB_PADDING: Dp = dp(6.);
/// How tall [`TitleBar::trailing`] is, which is a small button.
const TRAILING_HEIGHT: Dp = dp(24.);
/// Kept between a crumb's menu and the window's edges.
const MENU_MARGIN: Dp = dp(8.);

pub struct TitleBarProject {
    /// The letter on its tile.
    pub initial: SharedString,
    pub name: SharedString,
    /// What's checked out, once that's known.
    pub head: Option<TitleBarHead>,
    /// How many worktrees it has. Past its main one, a button after the branch says so.
    pub worktrees: usize,
}

/// What the crumb after the project says is checked out.
pub enum TitleBarHead {
    Branch(SharedString),
    /// The branch a rebase left to finish is moving.
    Rebasing(SharedString),
    /// No branch, only the commit with this short SHA.
    Detached(SharedString),
}

/// A part of the title bar that opens a menu under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleBarCrumb {
    Project,
    Branch,
    Worktrees,
}

#[derive(IntoElement)]
pub struct TitleBar {
    project: Option<TitleBarProject>,
    location: Option<AnyElement>,
    notices: (usize, usize),
    notices_open: bool,
    errors_reported: usize,
    on_notices: Option<Callback<()>>,
    controls: bool,
    on_close: Option<Callback<()>>,
    corner: Option<Pixels>,
    on_project: Option<Callback<()>>,
    on_branch: Option<Callback<()>>,
    on_worktrees: Option<Callback<()>>,
    menu: Option<(TitleBarCrumb, AnyElement)>,
    restricted: bool,
    on_restricted: Option<Callback<()>>,
    activity: Option<AnyElement>,
    server_items: Option<ServerItems>,
    update: Option<UpdateButton>,
    terminal: Option<AnyElement>,
    run: Option<RunButton>,
    trailing: Option<AnyElement>,
    settings_open: bool,
}

impl TitleBar {
    /// Where the macOS window buttons sit, inside the title bar's left end.
    #[expect(
        clippy::disallowed_methods,
        reason = "macOS places its buttons in window pixels"
    )]
    pub const TRAFFIC_LIGHTS: Point<Pixels> = point(px(14.), px(13.));

    /// With no project, the bar is empty apart from the window controls, as on the
    /// landing screen, where the palette is the page.
    pub fn new(project: Option<TitleBarProject>) -> Self {
        Self {
            project,
            location: None,
            notices: (0, 0),
            notices_open: false,
            errors_reported: 0,
            on_notices: None,
            controls: false,
            on_close: None,
            corner: None,
            on_project: None,
            on_branch: None,
            on_worktrees: None,
            menu: None,
            restricted: false,
            on_restricted: None,
            activity: None,
            server_items: None,
            update: None,
            terminal: None,
            run: None,
            trailing: None,
            settings_open: false,
        }
    }

    /// Shown in place of project › branch, on screens that aren't a project.
    pub fn location(mut self, location: impl IntoElement) -> Self {
        self.location = Some(location.into_any_element());
        self
    }

    /// The badge at the right end: an icon and a count for the errors and for the warnings held,
    /// outlined in the worse one. It's gone while both are zero.
    pub fn notices(mut self, errors: usize, warnings: usize, open: bool) -> Self {
        self.notices = (errors, warnings);
        self.notices_open = open;
        self
    }

    /// How many errors have arrived, repeats included. Each new one pulses the badge, so a failure
    /// that lands there is seen arriving.
    pub fn errors_reported(mut self, reported: usize) -> Self {
        self.errors_reported = reported;
        self
    }

    pub fn on_notices(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_notices = Some(callback(handler));
        self
    }

    /// Draws minimize, maximize and close, for platforms that leave them to the app.
    pub fn controls(mut self, controls: bool) -> Self {
        self.controls = controls;
        self
    }

    /// The close button's click, where the platform doesn't answer it itself.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }

    /// The radius of the window's top right corner, when it's known. What comes last in the bar
    /// is rounded to follow it, unless that's the window's controls.
    pub fn corner(mut self, corner: Option<Pixels>) -> Self {
        self.corner = corner;
        self
    }

    /// How round the top right of [`Self::trailing`] is to follow the window's corner. That takes
    /// an element already built, so its caller passes this on.
    pub fn trailing_radius(&self, window: &Window, cx: &App) -> Option<Dp> {
        self.corner_radius(end_gap(TRAILING_HEIGHT, window, cx), window)
    }

    /// How round the top right of what comes last is to follow the window's corner from `gap`
    /// inside it.
    fn corner_radius(&self, gap: Dp, window: &Window) -> Option<Dp> {
        let corner = self.corner.filter(|_| !self.controls)?;
        Some(Dp::from_pixels(corner, window.rem_size()) - gap)
    }

    pub fn on_project(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_project = Some(callback(handler));
        self
    }

    pub fn on_branch(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_branch = Some(callback(handler));
        self
    }

    pub fn on_worktrees(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_worktrees = Some(callback(handler));
        self
    }

    /// The menu open under `crumb`, which draws pressed and takes no click while it is: a click
    /// there is outside the menu, which closes it.
    pub fn menu(mut self, crumb: TitleBarCrumb, menu: impl IntoElement) -> Self {
        self.menu = Some((crumb, menu.into_any_element()));
        self
    }

    /// Says after the crumbs that the project's repository isn't trusted, so its language
    /// servers and Run are off.
    pub fn restricted(mut self, restricted: bool) -> Self {
        self.restricted = restricted;
        self
    }

    pub fn on_restricted(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_restricted = Some(callback(handler));
        self
    }

    /// Names Settings after the project in place of the branch, or alone with no project.
    pub fn settings_open(mut self, open: bool) -> Self {
        self.settings_open = open;
        self
    }

    /// Background work, before everything else on the right. Nothing shows there while idle.
    pub fn activity(mut self, activity: impl IntoElement) -> Self {
        self.activity = Some(activity.into_any_element());
        self
    }

    /// What the project's language servers say, after the background work, so it stays put as that
    /// comes and goes.
    pub fn server_items(mut self, items: ServerItems) -> Self {
        self.server_items = Some(items);
        self
    }

    /// The Update button, just before the badge, while there's an update.
    pub fn update(mut self, update: UpdateButton) -> Self {
        self.update = Some(update);
        self
    }

    /// The Terminal button, just before Run.
    pub fn terminal(mut self, terminal: impl IntoElement) -> Self {
        self.terminal = Some(terminal.into_any_element());
        self
    }

    /// The Run button, between the badge and the window controls.
    pub fn run(mut self, run: RunButton) -> Self {
        self.run = Some(run);
        self
    }

    /// What a screen that isn't a project shows where Run stands on one.
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }
}

impl RenderOnce for TitleBar {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::Name("notices".into());
        let reported = transition(&id, self.errors_reported, window, cx);
        let server_items = (self.server_items.take()).map(|items| items.in_room_left(window, cx));
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let crumb = |id: &'static str| {
            div()
                .id(id)
                .debug_selector(|| id.into())
                .occlude()
                .relative()
                .flex()
                .items_center()
                .gap_2()
                .h(density.title_button_height)
                .px(CRUMB_PADDING)
                .rounded(density.radius_md)
        };
        let bar_height = bar_height(density);
        let last_height = match self.trailing {
            Some(_) => TRAILING_HEIGHT,
            None => density.title_button_height,
        };
        let end_gap = end_gap(last_height, window, cx);
        let corner_radius = self.corner_radius(end_gap, window);
        let mut menu = self.menu;
        let open = menu.as_ref().map(|(crumb, _)| *crumb);
        // `crumb` with its menu under it while that's open, or else taking a click, which
        // `on_click` answers by opening it.
        let mut opening = |crumb: Stateful<Div>, opens, on_click: Option<Callback<()>>| {
            let menu = menu.take_if(|(open, _)| *open == opens);
            let menu = menu.map(|(_, menu)| menu_under(menu, opens, bar_height, window));
            crumb
                .opens_menu(menu.is_some(), |colors| colors.surface_hover, on_click, cx)
                .children(menu)
        };

        let mut settings = self.settings_open.then(|| {
            let settings = crumb("settings-crumb").child(
                div()
                    .typeset(density.body)
                    .text_color(colors.text_strong)
                    .child("Settings"),
            );
            clicked(settings, None, colors).into_any_element()
        });
        let location = self.project.map(|project| {
            let name = crumb("project")
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(TILE)
                        .rounded(density.radius_sm)
                        .bg(colors.surface_selected)
                        .text_color(colors.text_strong)
                        .typeset(density.label)
                        .child(project.initial),
                )
                .child({
                    let name = project.name;
                    div()
                        .debug_selector(|| format!("project:{name}"))
                        .typeset(density.body)
                        .text_color(colors.text_strong)
                        .child(name)
                });
            let name = match self.settings_open {
                // There the project's crumb goes back to the project.
                true => clicked(name, self.on_project, colors),
                false => opening(name, TitleBarCrumb::Project, self.on_project),
            };
            let head = project.head.filter(|_| !self.settings_open).map(|head| {
                let named = |kind: &'static str, name: SharedString| {
                    div()
                        .debug_selector(|| format!("{kind}:{name}"))
                        .font_family(theme.fonts.code.clone())
                        .text_color(colors.text)
                        .child(name)
                };
                let muted = || div().text_color(colors.text_muted);
                let (icon, says) = match head {
                    TitleBarHead::Branch(branch) => {
                        (IconName::GitBranch, vec![named("branch", branch)])
                    }
                    TitleBarHead::Rebasing(branch) => (
                        IconName::GitBranch,
                        vec![named("rebasing", branch), muted().child("rebasing")],
                    ),
                    TitleBarHead::Detached(sha) => {
                        let detached = muted().font_family(theme.fonts.code.clone());
                        (
                            IconName::GitCommitHorizontal,
                            vec![detached.child("detached"), named("detached", sha)],
                        )
                    }
                };
                let icon = Icon::new(icon).size(IconSize::Medium);
                let head = crumb("branch")
                    .gap_1p5()
                    .typeset(density.small)
                    .child(icon.color(colors.text_muted))
                    .children(says);
                opening(head, TitleBarCrumb::Branch, self.on_branch)
            });
            let worktrees = (project.worktrees > 1 && !self.settings_open).then(|| {
                let worktrees = crumb("worktrees")
                    .gap_1p5()
                    .ml_0p5()
                    .child(
                        Icon::new(IconName::FolderGit2)
                            .size(IconSize::Medium)
                            .color(colors.text_muted),
                    )
                    .child(
                        div()
                            .typeset(density.small)
                            .text_color(colors.text)
                            .child(project.worktrees.to_string()),
                    )
                    .when(open != Some(TitleBarCrumb::Worktrees), |worktrees| {
                        worktrees.with_tooltip(text_tooltip("Worktrees".into()))
                    });
                opening(worktrees, TitleBarCrumb::Worktrees, self.on_worktrees)
            });
            let restricted = self.restricted.then(|| {
                div()
                    .id("restricted")
                    .debug_selector(|| "restricted".into())
                    .occlude()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .h(density.title_button_height)
                    .px_2()
                    .ml_1p5()
                    .rounded(density.radius_md)
                    .bg(colors.surface_raised)
                    .hover(|pill| pill.bg(colors.surface_selected))
                    .typeset(density.small)
                    .text_color(colors.text_muted)
                    .child(
                        Icon::new(IconName::ShieldOff)
                            .size(IconSize::Small)
                            .color(colors.text_muted),
                    )
                    .child("Restricted")
                    .when_some(self.on_restricted, |pill, handler| {
                        pill.on_click(move |_, window, cx| handler((), window, cx))
                    })
            });
            div()
                .flex()
                .items_center()
                .min_w_0()
                // The crumbs keep their width, so what follows them never draws over the branch.
                .child(
                    div().flex_none().child(
                        Breadcrumb::new(
                            std::iter::once(name.into_any_element())
                                .chain(head.map(IntoElement::into_any_element))
                                .chain(settings.take()),
                        )
                        .chevron_size(IconSize::Medium),
                    ),
                )
                .children(worktrees)
                .children(restricted)
                .into_any_element()
        });
        // With no project, Settings stands alone.
        let titled = self.location.is_some();
        let location = self.location.or(location).or(settings);

        let badge_last = self.terminal.is_none() && self.run.is_none() && self.trailing.is_none();
        let badge_radius = nested(density.radius_md, corner_radius.filter(|_| badge_last));
        let (errors, warnings) = self.notices;
        let update_radius = corner_radius.filter(|_| badge_last && errors + warnings == 0);
        let badge = (errors + warnings > 0).then(|| {
            let worst = if errors > 0 {
                Tone::Error
            } else {
                Tone::Warning
            };
            let part = |tone: Tone, count: usize| {
                (count > 0).then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .children(tone.icon(IconSize::Medium, colors))
                        .child(count.to_string())
                })
            };
            let badge = div()
                .debug_selector(|| format!("badge:{errors}:{warnings}"))
                .id(id.clone())
                .occlude()
                .flex()
                .items_center()
                .gap_1p5()
                .h(density.title_button_height)
                .px_2()
                .rounded(density.radius_md)
                .rounded_tr(badge_radius)
                .border_1()
                .border_color(worst.outline(colors))
                .map(|badge| match self.notices_open {
                    true => badge.bg(colors.surface_selected),
                    false => badge.hover(|badge| badge.bg(colors.surface_hover)),
                })
                .typeset(density.small)
                .text_color(colors.text_strong)
                .children(part(Tone::Error, errors))
                .children(part(Tone::Warning, warnings))
                .when_some(self.on_notices, |badge, handler| {
                    badge.on_click(move |_, window, cx| handler((), window, cx))
                });
            let flash = faded(Tone::Error.outline(colors), PULSE_STRENGTH);
            let rest = match self.notices_open {
                true => colors.surface_selected,
                false => faded(flash, 0.),
            };
            match reported.moved() && reported.to > reported.from {
                true => badge
                    .animate(
                        reported.animation_id(&id, "pulse"),
                        Animation::new(PULSE).with_easing(ease_out_quint()),
                        move |badge, delta| badge.bg(mix(flash, rest, delta)),
                    )
                    .into_any_element(),
                false => badge.into_any_element(),
            }
        });

        let controls = self.controls.then(|| {
            div()
                .flex()
                .items_center()
                .gap_0p5()
                .child(
                    div()
                        .w(HAIRLINE)
                        .h(dp(16.))
                        .mx_1p5()
                        .bg(colors.border_subtle),
                )
                .child(window_control(
                    "minimize",
                    IconName::WindowMinimize,
                    WindowControlArea::Min,
                    None,
                ))
                .child(window_control(
                    "maximize",
                    IconName::WindowMaximize,
                    WindowControlArea::Max,
                    None,
                ))
                .child(window_control(
                    "close",
                    IconName::WindowClose,
                    WindowControlArea::Close,
                    self.on_close,
                ))
        });

        div()
            .flex()
            .flex_none()
            .items_center()
            .h(bar_height)
            .pl(crate::rail::icon_center(cx) - TILE / 2. - CRUMB_PADDING)
            .pr(end_gap)
            .when(cfg!(target_os = "macos"), |bar| {
                bar.pl(TRAFFIC_LIGHTS_WIDTH)
            })
            .border_b_1()
            .border_color(colors.border_subtle)
            .bg(colors.surface_panel)
            .font_family(theme.fonts.ui.clone())
            .child(
                drag_area("drag-left", window, cx)
                    .flex()
                    .items_center()
                    .min_w_0()
                    .when(titled, |left| left.flex_1())
                    .children(location),
            )
            .child(
                drag_area("drag-right", window, cx)
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_1p5()
                    .map(|right| match titled {
                        // What the screen says on the left takes all the room this leaves. A
                        // project's crumbs take only their own width, and the rest is this one's.
                        true => right.flex_none(),
                        false => right.flex_1().min_w_0(),
                    })
                    .children(self.activity)
                    .children(server_items)
                    .children(
                        self.update
                            .map(|update| update.corner_radius(update_radius)),
                    )
                    .children(badge)
                    .children(self.terminal)
                    .children(self.run.map(|run| run.corner_radius(corner_radius)))
                    .children(self.trailing)
                    .children(controls),
            )
    }
}

pub(crate) fn bar_height(density: &Density) -> Dp {
    density.row_height + dp(12.)
}

/// Right of the last thing in the bar, which is `height` tall. On macOS that's in the window's
/// rounded corner, so it's as far from the side as from the top.
fn end_gap(height: Dp, window: &Window, cx: &App) -> Dp {
    if !cfg!(target_os = "macos") {
        return dp(4.);
    }
    let line = Dp::from_pixels(HAIRLINE, window.rem_size());
    (bar_height(cx.density()) - line - height) / 2.
}

/// A control's own `radius`, or `corner` where that's rounder, for its corner that's in the
/// window's.
pub(crate) fn nested(radius: Dp, corner: Option<Dp>) -> Dp {
    corner.map_or(radius, |corner| corner.max(radius))
}

/// `crumb` lit under the pointer, and calling `on_click` when clicked.
fn clicked(
    crumb: Stateful<Div>,
    on_click: Option<Callback<()>>,
    colors: &theme::ThemeColors,
) -> Stateful<Div> {
    let hovered = colors.surface_hover;
    crumb
        .hover(move |crumb| crumb.bg(hovered))
        .when_some(on_click, |crumb, on_click| {
            crumb.on_click(move |_, window, cx| on_click((), window, cx))
        })
}

/// `menu` under the crumb it's a child of, no wider or taller than the window has room for.
fn menu_under(
    menu: AnyElement,
    crumb: TitleBarCrumb,
    bar_height: Dp,
    window: &Window,
) -> impl IntoElement + use<> {
    let rem = window.rem_size();
    let margin = MENU_MARGIN.to_pixels(rem);
    let room = window.viewport_size();
    let fitted = div()
        .debug_selector(move || format!("menu:{crumb:?}"))
        .flex()
        .flex_col()
        .max_w(room.width - margin * 2.)
        .max_h(room.height - bar_height.to_pixels(rem) - margin)
        .whitespace_normal()
        .child(menu);
    div()
        .absolute()
        .top_full()
        .left_0()
        .mt_1()
        .child(deferred(anchored().snap_to_window_with_margin(margin).child(fitted)).priority(1))
}

/// Space that moves the window when dragged and maximizes it when double-clicked. The move
/// starts on the first mouse move after a press, so a double-click still arrives. Windows moves
/// the window itself, through the control area.
fn drag_area(id: &'static str, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let pressed: Entity<bool> = window.use_keyed_state(
        ElementId::Name(format!("{id}-pressed").into()),
        cx,
        |_, _| false,
    );
    div()
        .id(id)
        .debug_selector(|| id.into())
        .h_full()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, {
            let pressed = pressed.clone();
            move |_, _, cx| {
                if !cfg!(target_os = "windows") {
                    pressed.write(cx, true);
                }
            }
        })
        .on_mouse_up(MouseButton::Left, {
            let pressed = pressed.clone();
            move |_, _, cx| pressed.write(cx, false)
        })
        .on_mouse_move(move |event, window, cx| {
            if *pressed.read(cx) {
                pressed.write(cx, false);
                if event.pressed_button == Some(MouseButton::Left) {
                    window.start_window_move();
                }
            }
        })
        .on_click(|event, window, _| {
            if event.click_count() == 2 {
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else {
                    window.zoom_window();
                }
            }
        })
}

/// Windows answers these itself through the control area, for snap layouts. It does so only
/// when the mouse up isn't handled first, and a button's click stops it, so there the button
/// takes no click. Elsewhere the click does it.
fn window_control(
    id: &'static str,
    icon: IconName,
    area: WindowControlArea,
    on_close: Option<Callback<()>>,
) -> impl IntoElement {
    let button = IconButton::new(id, icon)
        .size(dp(28.))
        .color(|colors| colors.text_faint);
    let button = if cfg!(target_os = "windows") {
        button
    } else {
        button.on_click(move |window, cx| match area {
            WindowControlArea::Min => window.minimize_window(),
            WindowControlArea::Max => window.zoom_window(),
            WindowControlArea::Close => {
                if let Some(on_close) = &on_close {
                    on_close((), window, cx)
                }
            }
            WindowControlArea::Drag => {}
        })
    };
    div().occlude().window_control_area(area).child(button)
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
