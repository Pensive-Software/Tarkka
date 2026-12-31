//! The root view's mock mode: the mock browser over the window, and the mocks it opens there.
//! Without the `mocks` feature the window never enters it.

#[cfg(feature = "mocks")]
use components::{Button, KeyList};
#[cfg(feature = "mocks")]
use gpui::{Action, App, Entity, Focusable, div, prelude::*};
use gpui::{AnyElement, Context, Div, Stateful, Window};
#[cfg(feature = "mocks")]
use theme::{ActiveTheme, dp};

use super::Tarkka;
#[cfg(feature = "mocks")]
use crate::{
    mock_browser::{MockBrowser, MockBrowserEvent, MockMode, NextMock, PreviousMock, ViewMocks},
    notices::NoticeOverlay,
    shortcut::shortcut,
    view_callback,
};

/// Off in a build made with `TARKKA_SHOWCASE` set, such as the website's. It can still start on a
/// mock, but offers no way to the others.
#[cfg(feature = "mocks")]
const OFFERS_MOCKS: bool = option_env!("TARKKA_SHOWCASE").is_none();

#[cfg(feature = "mocks")]
impl Tarkka {
    /// Ctrl Shift M: the browser from anywhere, closing the palette, back to it from a mock, or
    /// out of it.
    pub(crate) fn view_mocks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.mocks {
            None => {
                let browser = cx.new(MockBrowser::new);
                let subscription = cx.subscribe_in(&browser, window, Self::on_mock_browser_event);
                self.mocks = Some(MockMode::new(browser, subscription, window, cx));
                self.screen.close_palette();
            }
            Some(mode) if mode.shown.is_some() => mode.restore(cx),
            Some(_) => return self.back_from_mocks(window, cx),
        }
        if let Some(mode) = &self.mocks {
            window.focus(&mode.browser.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn on_mock_browser_event(
        &mut self,
        _: &Entity<MockBrowser>,
        event: &MockBrowserEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            MockBrowserEvent::Open { mock, component } => {
                if let Some(mode) = &mut self.mocks {
                    mode.steps_shown = true;
                }
                self.open_mock(mock.clone(), *component, window, cx)
            }
            MockBrowserEvent::Back => self.back_from_mocks(window, cx),
        }
    }

    /// Starts the window on `mock`, alone until the keys step to another.
    pub(crate) fn start_on_mock(
        &mut self,
        mock: mock::Mock,
        component: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.view_mocks(window, cx);
        if let Some(mode) = &mut self.mocks {
            mode.steps_shown = false;
            let id = mock.id();
            mode.browser
                .update(cx, |browser, cx| browser.select_mock(&id, cx));
        }
        self.open_mock(mock, component, window, cx);
    }

    fn step_mock(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(mode) = self.mocks.as_ref().filter(|mode| mode.shown.is_some()) {
            mode.browser
                .update(cx, |browser, cx| browser.open_beside(forward, cx));
        }
    }

    pub(crate) fn open_mock(
        &mut self,
        mock: mock::Mock,
        component: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mode) = &mut self.mocks {
            window.focus(&self.focus_handle, cx);
            mode.show(mock, component, window, cx);
            cx.notify();
        }
    }

    pub(crate) fn notices(&self) -> Entity<NoticeOverlay> {
        self.notices.clone()
    }

    pub(crate) fn mock_browser(&self) -> Option<Entity<MockBrowser>> {
        Some(self.mocks.as_ref()?.browser.clone())
    }

    /// Out of the mocks, to the project or landing screen as it was.
    fn back_from_mocks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_mocks(cx);
        self.focus_content(window, cx);
    }

    pub(super) fn leave_mocks(&mut self, cx: &mut Context<Self>) {
        if let Some(mut mode) = self.mocks.take() {
            mode.restore(cx);
            cx.notify();
        }
    }

    pub(super) fn in_mocks(&self) -> bool {
        self.mocks.is_some()
    }

    pub(super) fn mock_screen(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let mode = self.mocks.as_ref()?;
        let screen = mode.render(window, cx);
        if mode.shown.is_none() || !mode.steps_shown {
            return Some(screen);
        }
        // The bar has room of its own, since some mocks have a bar in the same place.
        Some(
            div()
                .flex()
                .flex_col()
                .size_full()
                .child(div().flex_1().min_h_0().child(screen))
                .child(self.mock_steps(mode, cx))
                .into_any_element(),
        )
    }

    fn mock_steps(&self, mode: &MockMode, cx: &Context<Self>) -> impl IntoElement + use<> {
        let bar = (mode.browser.read(cx).step_bar(cx))
            .help_open(mode.keys_open)
            .on_back(view_callback(cx, |this: &mut Self, _, cx| {
                this.step_mock(false, cx)
            }))
            .on_next(view_callback(cx, |this: &mut Self, _, cx| {
                this.step_mock(true, cx)
            }))
            .on_help(view_callback(cx, |this: &mut Self, _, cx| {
                if let Some(mode) = &mut this.mocks {
                    mode.keys_open = !mode.keys_open;
                    cx.notify();
                }
            }));
        let keys = mode.keys_open.then(|| {
            let rows: [(_, &dyn Action); 3] = [
                ("Next mock", &NextMock),
                ("Previous mock", &PreviousMock),
                ("All the mocks", &ViewMocks),
            ];
            let rows = rows.map(|(label, action)| {
                let keys = shortcut(action, cx).into_iter().collect();
                (label.into(), keys)
            });
            div()
                .absolute()
                .bottom_full()
                .pb_2()
                .child(KeyList::new(rows))
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .justify_center()
            .p(dp(8.))
            .border_t_1()
            .border_color(cx.theme().colors.border_subtle)
            .child(bar)
            .children(keys)
    }

    /// The landing screen's way to the mock browser, which a window shown inside a mock leaves
    /// out, so its mocks show what the app does.
    pub(super) fn mocks_button(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        if !OFFERS_MOCKS || !self.is_window_root(window, cx) {
            return None;
        }
        let button = Button::new("view-mocks", "Mock browser")
            .when_some(shortcut(&ViewMocks, cx), Button::shortcut)
            .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                this.view_mocks(window, cx)
            }));
        Some(button.into_any_element())
    }

    pub(super) fn on_mock_keys(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        if !OFFERS_MOCKS {
            return root;
        }
        root.on_action(Self::from_window_root(
            cx,
            |this, _: &ViewMocks, window, cx| this.view_mocks(window, cx),
        ))
        .on_action(Self::from_window_root(cx, |this, _: &NextMock, _, cx| {
            this.step_mock(true, cx)
        }))
        .on_action(Self::from_window_root(
            cx,
            |this, _: &PreviousMock, _, cx| this.step_mock(false, cx),
        ))
    }

    /// A listener that a window shown inside a mock leaves to the real one.
    fn from_window_root<A: Action>(
        cx: &Context<Self>,
        act: fn(&mut Self, &A, &mut Window, &mut Context<Self>),
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, action, window, cx| {
            if this.is_window_root(window, cx) {
                act(this, action, window, cx)
            } else {
                cx.propagate()
            }
        })
    }
}

#[cfg(not(feature = "mocks"))]
impl Tarkka {
    pub(super) fn leave_mocks(&mut self, _: &mut Context<Self>) {}

    pub(super) fn in_mocks(&self) -> bool {
        false
    }

    pub(super) fn mock_screen(&self, _: &Window, _: &Context<Self>) -> Option<AnyElement> {
        None
    }

    pub(super) fn mocks_button(&self, _: &Window, _: &Context<Self>) -> Option<AnyElement> {
        None
    }

    pub(super) fn on_mock_keys(root: Stateful<Div>, _: &mut Context<Self>) -> Stateful<Div> {
        root
    }
}
