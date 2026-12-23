//! The mock browser: every mock by subject with its thumbnail, and the mock opened from it in
//! place of the window's content.

use std::{cell::Cell, collections::HashMap, rc::Rc, sync::Arc};

use components::{Breadcrumb, Kbd, ListRow, SmoothScroll, Step, StepBar, TitleBar, draw_again};
use gpui::{
    Action, AnyElement, AnyView, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    Global, ObjectFit, RenderImage, SharedString, Stateful, Subscription, Window, actions, div,
    img, prelude::*,
};
use mock::{Mock, grid};
use model::Notices;
use settings::Settings;
use theme::{ActiveTheme, Density, IconSize, Theme, Typeset, WindowTheme, dp};

use crate::{
    key_binding, search_field::search_field, shortcut::shortcut, text_editing,
    text_input::TextInput, view_callback_with, window_frame::draws_window_controls,
};

actions!(
    mock_browser,
    [
        ViewMocks,
        RowUp,
        RowDown,
        NextSubject,
        PreviousSubject,
        OpenMock,
        Back,
        NextMock,
        PreviousMock
    ]
);

const CONTEXT: &str = "MockBrowser";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("secondary-shift-m", ViewMocks, None, cx),
        key_binding("secondary-shift-pagedown", NextMock, None, cx),
        key_binding("secondary-shift-pageup", PreviousMock, None, cx),
        key_binding("up", RowUp, Some(CONTEXT), cx),
        key_binding("down", RowDown, Some(CONTEXT), cx),
        key_binding("tab", NextSubject, Some(CONTEXT), cx),
        key_binding("shift-tab", PreviousSubject, Some(CONTEXT), cx),
        key_binding("enter", OpenMock, Some(CONTEXT), cx),
        key_binding("escape", Back, Some(CONTEXT), cx),
    ]);
}

/// Each mock's thumbnail by its id, filled in as they render.
#[derive(Default)]
pub struct MockThumbnails(HashMap<String, Arc<RenderImage>>);

impl Global for MockThumbnails {}

impl MockThumbnails {
    pub fn insert(id: String, thumbnail: Arc<RenderImage>, cx: &mut App) {
        cx.default_global::<Self>().0.insert(id, thumbnail);
    }
}

/// The views' mocks, then the components'.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Views,
    Components,
}

struct Subject {
    name: &'static str,
    group: Group,
    mocks: Vec<Mock>,
}

pub enum MockBrowserEvent {
    Open { mock: Mock, component: bool },
    Back,
}

pub struct MockBrowser {
    subjects: Vec<Subject>,
    input: Entity<TextInput>,
    /// Index into `subjects`.
    selected: usize,
    /// Index into the selected subject's mocks that match the filter.
    focused: usize,
    subjects_scroll: SmoothScroll,
    mocks_scroll: SmoothScroll,
    /// Set when the selection moves, until each list has scrolled to show it.
    subject_moved: Rc<Cell<bool>>,
    mock_moved: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<MockBrowserEvent> for MockBrowser {}

/// Focus goes to the filter, so typing narrows the mocks at once.
impl Focusable for MockBrowser {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl MockBrowser {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut subjects: Vec<Subject> = Vec::new();
        let groups = [
            (Group::Views, crate::mocks()),
            (Group::Components, components::mocks()),
        ];
        for (group, mocks) in groups {
            for mock in mocks {
                match subjects.last_mut() {
                    Some(subject) if subject.name == mock.subject => subject.mocks.push(mock),
                    _ => subjects.push(Subject {
                        name: mock.subject,
                        group,
                        mocks: vec![mock],
                    }),
                }
            }
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Filter mocks", cx);
            input
        });
        let subscriptions = vec![
            cx.subscribe(&input, |this: &mut Self, _, _, cx| this.filter_changed(cx)),
            cx.observe_global::<MockThumbnails>(|_, cx| cx.notify()),
        ];
        Self {
            subjects,
            input,
            selected: 0,
            focused: 0,
            subjects_scroll: SmoothScroll::new(),
            mocks_scroll: SmoothScroll::new(),
            subject_moved: Rc::default(),
            mock_moved: Rc::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The mocks of `subject` whose `<subject>/<name>` contains the filter, in any case.
    fn matching<'a>(&self, subject: &'a Subject, cx: &App) -> Vec<&'a Mock> {
        let filter = self.input.read(cx).text().to_lowercase();
        subject
            .mocks
            .iter()
            .filter(|mock| mock.id().contains(&filter))
            .collect()
    }

    /// Indexes of the subjects with a mock that matches the filter.
    fn visible(&self, cx: &App) -> Vec<usize> {
        (0..self.subjects.len())
            .filter(|&index| !self.matching(&self.subjects[index], cx).is_empty())
            .collect()
    }

    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        let visible = self.visible(cx);
        if !visible.contains(&self.selected)
            && let Some(&first) = visible.first()
        {
            self.selected = first;
        }
        self.select(self.selected, cx);
    }

    /// Shows the subject called `name`, as clicking it in the list does.
    pub fn select_subject(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(index) = self
            .subjects
            .iter()
            .position(|subject| subject.name == name)
        {
            self.select(index, cx);
        }
    }

    pub fn set_filter(&mut self, filter: &str, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_text(filter, cx));
        self.filter_changed(cx);
    }

    /// Selects the mock whose id is `id`.
    pub fn select_mock(&mut self, id: &str, cx: &mut Context<Self>) {
        let place = self.visible(cx).into_iter().find_map(|index| {
            let mocks = self.matching(&self.subjects[index], cx);
            let mock = mocks.iter().position(|mock| mock.id() == id)?;
            Some((index, mock))
        });
        if let Some((subject, mock)) = place {
            self.select(subject, cx);
            self.focus_mock(mock, cx);
        }
    }

    fn select(&mut self, subject: usize, cx: &mut Context<Self>) {
        self.selected = subject;
        self.subject_moved.set(true);
        self.focus_mock(0, cx);
    }

    fn focus_mock(&mut self, index: usize, cx: &mut Context<Self>) {
        self.focused = index;
        self.mock_moved.set(true);
        cx.notify();
    }

    fn step_subject(&mut self, step: isize, cx: &mut Context<Self>) {
        let visible = self.visible(cx);
        let Some(position) = visible.iter().position(|&index| index == self.selected) else {
            return;
        };
        let position = position.saturating_add_signed(step).min(visible.len() - 1);
        self.select(visible[position], cx);
    }

    fn step_mock(&mut self, step: isize, cx: &mut Context<Self>) {
        let last = self.count(self.selected, cx).saturating_sub(1);
        let to = self.focused.saturating_add_signed(step).min(last);
        self.focus_mock(to, cx);
    }

    /// Moves a row up or down the grid. Down from above a gap in the last row goes to the last
    /// mock.
    fn step_row(&mut self, step: isize, cx: &mut Context<Self>) {
        let count = self.count(self.selected, cx);
        let columns = grid::columns(count);
        let row = (self.focused / columns).checked_add_signed(step);
        if let Some(row) = row.filter(|row| row * columns < count) {
            let to = row * columns + self.focused % columns;
            self.focus_mock(to.min(count - 1), cx);
        }
    }

    /// How many of `subject`'s mocks match the filter.
    fn count(&self, subject: usize, cx: &App) -> usize {
        self.matching(&self.subjects[subject], cx).len()
    }

    /// The mock before or after the selected one, in the next subject over past the end of its
    /// own.
    fn beside(&self, forward: bool, cx: &App) -> Option<(usize, usize)> {
        let visible = self.visible(cx);
        let at = visible.iter().position(|&index| index == self.selected)?;
        if forward {
            if self.focused + 1 < self.count(self.selected, cx) {
                return Some((self.selected, self.focused + 1));
            }
            Some((*visible.get(at + 1)?, 0))
        } else {
            if let Some(before) = self.focused.checked_sub(1) {
                return Some((self.selected, before));
            }
            let before = visible[at.checked_sub(1)?];
            Some((before, self.count(before, cx) - 1))
        }
    }

    /// Opens the mock [`Self::beside`] the selected one.
    pub(crate) fn open_beside(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some((subject, mock)) = self.beside(forward, cx) {
            self.select(subject, cx);
            self.open(mock, cx);
        }
    }

    /// Selects and opens the selected subject's mock at `index`.
    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        self.focus_mock(index, cx);
        let subject = &self.subjects[self.selected];
        if let Some(mock) = self.matching(subject, cx).get(index) {
            cx.emit(MockBrowserEvent::Open {
                mock: (*mock).clone(),
                component: subject.group == Group::Components,
            });
        }
    }

    /// The bar that steps through the mocks while one is open, from the selected one.
    pub(crate) fn step_bar(&self, cx: &App) -> StepBar {
        let step = |label, action: &dyn Action, forward| {
            Step::new(label, shortcut(action, cx)).enabled(self.beside(forward, cx).is_some())
        };
        let count = self.count(self.selected, cx);
        StepBar::new(
            "mock-steps",
            step("Previous", &PreviousMock, false),
            step("Next", &NextMock, true),
            format!("{} of {count}", self.focused + 1),
        )
    }

    fn sidebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut group = None;
        let mut selected_row = 0;
        for index in self.visible(cx) {
            let subject = &self.subjects[index];
            if group != Some(subject.group) {
                group = Some(subject.group);
                rows.push(
                    div()
                        .pt_2p5()
                        .pb_1()
                        .px_4()
                        .typeset(density.label)
                        .text_color(colors.text_faint)
                        .child(match subject.group {
                            Group::Views => "Views",
                            Group::Components => "Components",
                        })
                        .into_any_element(),
                );
            }
            if index == self.selected {
                selected_row = rows.len();
            }
            rows.push(
                div()
                    .px_2()
                    .child(
                        ListRow::new(("subject", index), subject.name)
                            .trailing(
                                div()
                                    .typeset(density.small)
                                    .text_color(colors.faint_text(index == self.selected))
                                    .child(self.matching(subject, cx).len().to_string()),
                            )
                            .selected(index == self.selected)
                            .on_click(view_callback_with(
                                cx,
                                move |this: &mut Self, _: usize, _, cx| this.select(index, cx),
                            )),
                    )
                    .into_any_element(),
            );
        }
        let rows = list(
            "subjects",
            &self.subjects_scroll,
            selected_row,
            &self.subject_moved,
            cx,
        )
        .flex_1()
        .min_h_0()
        .pb_2()
        .children(rows);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(dp(220.))
            .border_r_1()
            .border_color(colors.border_subtle)
            .bg(colors.surface_panel)
            .child(search_field(&self.input, None, window, cx).m_2())
            .child(rows)
    }

    fn grid(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let subject = &self.subjects[self.selected];
        let mocks = self.matching(subject, cx);
        let largest = grid::largest(mocks.iter().map(|mock| mock.size));
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let thumbnails = cx.try_global::<MockThumbnails>();
        let cards = mocks.iter().enumerate().map(|(index, mock)| {
            let thumbnail = thumbnails.and_then(|thumbnails| thumbnails.0.get(&mock.id()));
            div()
                .id(("mock", index))
                .debug_selector(|| format!("mock-card:{}", mock.id()))
                .flex()
                .flex_col()
                .min_w_0()
                .rounded(density.radius_md)
                .border_1()
                .border_color(if index == self.focused {
                    colors.border_focus
                } else {
                    colors.border
                })
                .overflow_hidden()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.open(index, cx)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(dp(30.))
                        .px_2p5()
                        .border_b_1()
                        .border_color(colors.border_subtle)
                        .bg(colors.surface_raised)
                        .typeset(density.small)
                        .child(
                            div()
                                .text_color(colors.text_faint)
                                .child(format!("{:02}", index + 1)),
                        )
                        .child(
                            div()
                                .typeset(density.label)
                                .text_color(colors.text_strong)
                                .truncate()
                                .child(mock.name),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w_full()
                        .aspect_ratio(largest.width / largest.height)
                        .bg(colors.surface_app)
                        .map(|thumb| match thumbnail {
                            Some(image) => thumb.child(
                                img(image.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            ),
                            None => thumb
                                .bg(colors.surface_panel)
                                .typeset(density.small)
                                .text_color(colors.text_disabled)
                                .child("Rendering"),
                        }),
                )
        });
        let columns = grid::columns(mocks.len());
        let mut cards = cards.collect::<Vec<_>>().into_iter();
        let rows = (0..mocks.len().div_ceil(columns)).map(|_| {
            div()
                .grid()
                .grid_cols(columns as u16)
                .gap_4()
                .pt_4()
                .children(cards.by_ref().take(columns).collect::<Vec<_>>())
        });
        let heading = div()
            .child(
                div()
                    .typeset(density.heading)
                    .text_color(colors.text_strong)
                    .child(subject.name),
            )
            .child(
                div()
                    .mt_0p5()
                    .typeset(density.small)
                    .text_color(colors.text_faint)
                    .child(grid::summary(subject.name, mocks.len(), largest)),
            );
        // The first row brings the heading above it into view too.
        let shown = match self.focused / columns {
            0 => 0,
            row => row + 1,
        };
        list("mocks", &self.mocks_scroll, shown, &self.mock_moved, cx)
            .flex_1()
            .min_w_0()
            .pt_5()
            .px_6()
            .pb_6()
            .child(heading)
            .children(rows)
    }
}

/// A list scrolled by `scroll`, which brings its child at `selected` into view once `moved` is
/// set. The child's place is known only once it's laid out, so that takes another frame.
fn list<V: 'static>(
    id: &'static str,
    scroll: &SmoothScroll,
    selected: usize,
    moved: &Rc<Cell<bool>>,
    cx: &Context<V>,
) -> Stateful<Div> {
    let (moved, handle) = (moved.clone(), scroll.clone());
    let list = div().on_children_prepainted(move |_, window, _| {
        if moved.take() && handle.show_child(selected) {
            draw_again(window);
        }
    });
    scroll.scrolls(list.id(id), cx)
}

impl Render for MockBrowser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors.clone();
        let density = cx.density().clone();
        let hint = |keys: Option<SharedString>, label: &'static str| {
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .children(keys.map(Kbd::new))
                .child(label)
        };
        // The arrows name several bindings, so they stay as drawn.
        let arrows = |keys: &'static str| Some(SharedString::from(keys));
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &RowUp, _, cx| this.step_row(-1, cx)))
            .on_action(cx.listener(|this, _: &RowDown, _, cx| this.step_row(1, cx)))
            .on_action(cx.listener(|this, _: &NextSubject, _, cx| this.step_subject(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousSubject, _, cx| this.step_subject(-1, cx)))
            .on_action(cx.listener(|this, _: &OpenMock, _, cx| this.open(this.focused, cx)))
            .on_action(cx.listener(|_, _: &Back, _, cx| cx.emit(MockBrowserEvent::Back)))
            // Left and right pick a mock rather than move the filter's cursor.
            .capture_action(cx.listener(|this, _: &text_editing::Left, _, cx| {
                this.step_mock(-1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &text_editing::Right, _, cx| {
                this.step_mock(1, cx);
                cx.stop_propagation();
            }))
            .flex()
            .flex_col()
            .size_full()
            .child(title_bar(&[self.subjects[self.selected].name], window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(window, cx))
                    .child(self.grid(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_4()
                    .h(dp(36.))
                    .px_3()
                    .border_t_1()
                    .border_color(colors.border_subtle)
                    .typeset(density.small)
                    .text_color(colors.text_faint)
                    .child(hint(shortcut(&OpenMock, cx), "Open"))
                    .child(hint(arrows("↑↓←→"), "Mock"))
                    .child(hint(shortcut(&NextSubject, cx), "Subject"))
                    .child(hint(shortcut(&Back, cx), "Back to where you were")),
            )
    }
}

/// The title bar over the mocks, with the window controls and a breadcrumb from Mocks down
/// through `place`.
fn title_bar(place: &[&'static str], window: &Window, cx: &App) -> TitleBar {
    let colors = &cx.theme().colors;
    let crumbs = std::iter::once("Mocks")
        .chain(place.iter().copied())
        .enumerate()
        .map(|(depth, crumb)| {
            let color = if depth == place.len() {
                colors.text_strong
            } else {
                colors.text_muted
            };
            div()
                .text_color(color)
                .child(SharedString::new_static(crumb))
        });
    let location = Breadcrumb::new(crumbs).chevron_size(IconSize::Medium);
    TitleBar::new(None)
        .location(div().pl_1p5().typeset(cx.density().body).child(location))
        .controls(draws_window_controls(window))
}

/// A mock opened from the browser.
pub(crate) struct ShownMock {
    mock: Mock,
    view: AnyView,
    component: bool,
}

/// A window's visit to the mocks: the browser, the mock opened from it, and the app's state to
/// put back after it.
pub(crate) struct MockMode {
    pub browser: Entity<MockBrowser>,
    pub shown: Option<ShownMock>,
    /// Whether the bar that steps through the mocks shows under the open one. A demo that starts
    /// on a mock shows it alone, as recordings do.
    pub steps_shown: bool,
    /// Whether the list of keys shows over the bar.
    pub keys_open: bool,
    saved: SavedApp,
    _subscription: Subscription,
}

/// What a mock can change for the whole app. Mocks such as the Dense ones change the theme and
/// density, others set settings, and each gets a notices store of its own in place of the app's.
struct SavedApp {
    theme: Theme,
    density: Density,
    notices: Entity<Notices>,
    settings: String,
}

impl SavedApp {
    fn new(window: &Window, cx: &mut App) -> Self {
        Self {
            theme: window.theme(cx).clone(),
            density: window.density(cx).clone(),
            notices: Notices::global(cx),
            settings: cx.default_global::<Settings>().source().to_string(),
        }
    }

    fn restore(&self, cx: &mut App) {
        if cx.default_global::<Settings>().source() != self.settings {
            Settings::load(&self.settings, cx);
        }
        cx.set_global(self.theme.clone());
        cx.set_global(self.density.clone());
        Notices::set_global(self.notices.clone(), cx);
    }
}

impl MockMode {
    pub fn new(
        browser: Entity<MockBrowser>,
        subscription: Subscription,
        window: &Window,
        cx: &mut App,
    ) -> Self {
        Self {
            browser,
            shown: None,
            steps_shown: true,
            keys_open: false,
            saved: SavedApp::new(window, cx),
            _subscription: subscription,
        }
    }

    /// Opens `mock` on the theme and density the window had before the mocks, with notices of its
    /// own.
    pub fn show(&mut self, mock: Mock, component: bool, window: &mut Window, cx: &mut App) {
        self.restore(cx);
        Notices::set_global(cx.new(|_| Notices::default()), cx);
        let view = mock.build(window, cx);
        self.shown = Some(ShownMock {
            mock,
            view,
            component,
        });
    }

    /// Back to the browser, or out of the mocks when `self` is dropped next.
    pub fn restore(&mut self, cx: &mut App) {
        self.shown = None;
        self.saved.restore(cx);
    }

    /// A view mock fills the window, title bar and all. A component mock sits centered at its
    /// size under the mocks' title bar, labeled, so its edges show.
    pub fn render(&self, window: &Window, cx: &App) -> AnyElement {
        let Some(shown) = &self.shown else {
            return self.browser.clone().into_any_element();
        };
        let selector = || format!("mock:{}", shown.mock.id());
        if !shown.component {
            return div()
                .size_full()
                .debug_selector(selector)
                .child(shown.view.clone())
                .into_any_element();
        }
        let colors = &cx.theme().colors;
        let density = cx.density();
        let size = shown.mock.size;
        let mock = div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .typeset(density.small)
                    .text_color(colors.text_faint)
                    .child(format!(
                        "{} · {} × {}",
                        shown.mock.id().replace('/', " / "),
                        size.width.as_f32(),
                        size.height.as_f32()
                    )),
            )
            .child(
                div()
                    .w(size.width)
                    .h(size.height)
                    .flex_none()
                    .rounded(density.radius_md)
                    .border_1()
                    .border_color(colors.border_subtle)
                    .overflow_hidden()
                    .child(shown.view.clone()),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .debug_selector(selector)
            .child(title_bar(
                &[shown.mock.subject, shown.mock.name],
                window,
                cx,
            ))
            .child(mock)
            .into_any_element()
    }
}

mod mocks;
pub(crate) use mocks::mocks;

#[cfg(test)]
mod tests;
