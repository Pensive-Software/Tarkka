//! The rail of panels down the project view's side, with the gear at its foot, then the panel it
//! shows at the width that panel's edge was dragged to. The project view holds it, tells it which
//! panel shows, and follows what's picked on it through [`RailEvent`] and [`GearClicked`].

use components::{Rail, RailItem, ResizeHandle};
use gpui::{AnyView, Context, Entity, EventEmitter, Subscription, Window, div, prelude::*};
use model::Notice;
use strum::VariantArray;
use theme::{Dp, dp};

use super::{Control, Panel, show_notice};
use crate::{
    PANEL,
    control_notice::ControlNotice,
    rail_gear::{GearClicked, rail_gear},
    view_callback, view_callback_with,
};

/// The narrowest the panel drags to. It's never wider than half the window.
pub(super) const NARROWEST: Dp = dp(200.);

/// What happened on the rail that the view it's in follows.
pub(crate) enum RailEvent {
    /// A panel was picked to show.
    PanelPicked(Panel),
}

pub(crate) struct PanelRail {
    /// The notices on the view's controls and on the rail's panels, one tooltip at a time between
    /// them.
    notice: Entity<ControlNotice<Control>>,
    changes_panel: AnyView,
    files_panel: AnyView,
    /// `None` while the project has no pull requests to show.
    pull_requests_panel: Option<AnyView>,
    /// The panel shown beside the rail.
    panel: Panel,
    /// How wide its edge was dragged, before it's kept within the window.
    panel_width: Dp,
    hovered: Option<usize>,
    gear_hovered: bool,
    _noticed: Subscription,
}

impl EventEmitter<RailEvent> for PanelRail {}

impl EventEmitter<GearClicked> for PanelRail {}

impl PanelRail {
    /// The rail beside `changes_panel` or `files_panel`, showing the first panel.
    pub(super) fn new(
        notice: Entity<ControlNotice<Control>>,
        changes_panel: AnyView,
        files_panel: AnyView,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            _noticed: cx.observe(&notice, |_, _, cx| cx.notify()),
            notice,
            changes_panel,
            files_panel,
            pull_requests_panel: None,
            panel: Panel::VARIANTS[0],
            panel_width: PANEL,
            hovered: None,
            gear_hovered: false,
        }
    }

    pub(super) fn panel(&self) -> Panel {
        self.panel
    }

    /// Shows `panel` beside the rail.
    pub(super) fn show(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.panel = panel;
        cx.notify();
    }

    /// Gives Pull requests something to show.
    #[cfg(feature = "mocks")]
    pub(super) fn set_pull_requests(&mut self, panel: AnyView) {
        self.pull_requests_panel = Some(panel);
    }

    /// Answers a panel with nothing in it yet with a notice on its button.
    pub(super) fn answer_unwired(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let control = Control::Panel(panel);
        show_notice(&self.notice, control, Notice::not_wired(control.name()), cx);
    }

    pub(super) fn panel_width(&self) -> Dp {
        self.panel_width
    }

    pub(super) fn set_panel_width(&mut self, width: Dp) {
        self.panel_width = width;
    }

    /// The panels on the rail, those with nothing in them yet answering with a notice, and the
    /// gear at the foot.
    fn rail(&self, cx: &mut Context<Self>) -> Rail {
        let items = Panel::VARIANTS
            .iter()
            .map(|panel| RailItem {
                icon: panel.icon(),
                name: panel.name().into(),
                dimmed: false,
            })
            .collect();
        let notices = self.notice.read(cx);
        let notice = Panel::VARIANTS.iter().find_map(|&panel| {
            let control = Control::Panel(panel);
            let tooltip = notices.tooltip(control)?;
            Some((
                panel.index(),
                notices.tone(control),
                tooltip.into_any_element(),
            ))
        });
        Rail::new(items, self.panel.index())
            .hovered(self.hovered)
            .notice(notice)
            .tools([rail_gear(
                false,
                false,
                self.gear_hovered,
                |rail: &mut Self, hovered| rail.gear_hovered = hovered,
                cx,
            )])
            .on_select(view_callback_with(cx, |_: &mut Self, index, _, cx| {
                cx.emit(RailEvent::PanelPicked(Panel::VARIANTS[index]))
            }))
            .on_hover(view_callback_with(cx, |this: &mut Self, index, _, cx| {
                this.hovered = index;
                cx.notify();
            }))
    }

    /// The shown panel at the width the user dragged it to.
    fn side_panel(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = match self.panel {
            Panel::Files => self.files_panel.clone(),
            Panel::Changes => self.changes_panel.clone(),
            Panel::PullRequests => (self.pull_requests_panel.clone())
                .expect("it only shows once there are pull requests"),
        };
        // The handle measures from where the edge was drawn, which is this width, however many
        // moves arrive before the next frame.
        let shown = self.shown_panel_width(window);
        div()
            .relative()
            .flex()
            .flex_none()
            .w(shown)
            .child(panel)
            .child(
                ResizeHandle::new("panel-edge")
                    .on_resize(view_callback_with(cx, move |this, by, window, cx| {
                        this.panel_width = shown + Dp::from_pixels(by, window.rem_size());
                        cx.notify();
                    }))
                    .on_reset(view_callback(cx, |this, _, cx| {
                        this.panel_width = PANEL;
                        cx.notify();
                    })),
            )
    }

    /// The width it was dragged to, kept within what fits the window now.
    fn shown_panel_width(&self, window: &Window) -> Dp {
        let window_width = Dp::from_pixels(window.viewport_size().width, window.rem_size());
        self.panel_width.min(window_width / 2.).max(NARROWEST)
    }
}

impl Render for PanelRail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .child(self.rail(cx))
            .child(self.side_panel(window, cx))
    }
}
