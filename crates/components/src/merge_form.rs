//! Where someone merges a pull request: how, with which message, and what goes with it or stands in
//! its way.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, FontWeight, Pixels, SharedString, Size, Window, div, prelude::*,
};
use theme::{ActiveTheme, ColorRole, dp};

use crate::{
    Button, ButtonStyle, Callback, FadeText, Icon, IconName, SegmentedControl, Tone, callback,
    child_id,
    form_panel::{FormLine, FormPanel, clicks},
    text_area::text_area,
};

const MUTED: ColorRole = |colors| colors.text_muted;

/// The parts of the message of the commit it makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessagePart {
    Title,
    Body,
}

#[derive(IntoElement)]
pub struct MergeForm {
    id: ElementId,
    title: SharedString,
    queue: Option<SharedString>,
    makes: Option<SharedString>,
    room: Size<Pixels>,
    methods: Vec<[&'static str; 2]>,
    method: usize,
    pulls: Vec<(usize, SharedString)>,
    message: Option<[AnyElement; 2]>,
    focused: Option<MessagePart>,
    unsent: usize,
    pushed: Option<(SharedString, &'static str)>,
    blocked: Option<SharedString>,
    failed: Option<SharedString>,
    merging: bool,
    done: Option<&'static str>,
    keys: [Option<SharedString>; 2],
    on_method: Option<Callback<usize>>,
    on_show_commits: Option<Callback<()>>,
    on_cancel: Option<Callback<()>>,
    on_merge: Option<Callback<()>>,
}

impl MergeForm {
    /// How many rows the input of the message's body should show.
    pub const ROWS: usize = 3;

    /// It's never larger than `room`, and what doesn't fit over its buttons scrolls.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        room: Size<Pixels>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            queue: None,
            makes: None,
            room,
            methods: Vec::new(),
            method: 0,
            pulls: Vec::new(),
            message: None,
            focused: None,
            unsent: 0,
            pushed: None,
            blocked: None,
            failed: None,
            merging: false,
            done: None,
            keys: [None, None],
            on_method: None,
            on_show_commits: None,
            on_cancel: None,
            on_merge: None,
        }
    }

    /// Says which merge queue it goes through. That comes first, so a short window shows it.
    pub fn queue(mut self, queue: Option<impl Into<SharedString>>) -> Self {
        self.queue = queue.map(Into::into);
        self
    }

    /// Says which commits its base gets.
    pub fn makes(mut self, makes: Option<impl Into<SharedString>>) -> Self {
        self.makes = makes.map(Into::into);
        self
    }

    /// The name of each way to merge, the one it has in little room, and which way is picked. A single
    /// one isn't offered.
    pub fn methods(
        mut self,
        methods: impl IntoIterator<Item = [&'static str; 2]>,
        picked: usize,
    ) -> Self {
        self.methods = methods.into_iter().collect();
        self.method = picked;
        self
    }

    /// The number and title of each one that merges, the last to merge first. A single one isn't
    /// listed.
    pub fn pulls(mut self, pulls: impl IntoIterator<Item = (usize, SharedString)>) -> Self {
        self.pulls = pulls.into_iter().collect();
        self
    }

    /// The inputs of the message, without which there's none to write, and the one that has the
    /// keyboard.
    pub fn message(
        mut self,
        title: impl IntoElement,
        body: impl IntoElement,
        focused: Option<MessagePart>,
    ) -> Self {
        self.message = Some([title.into_any_element(), body.into_any_element()]);
        self.focused = focused;
        self
    }

    /// How many of the person's comments wait for a review, which merging doesn't send.
    pub fn unsent(mut self, count: usize) -> Self {
        self.unsent = count;
        self
    }

    /// Commits the person hasn't seen, which it can't merge before they do. The first part says who
    /// pushed them, such as "ragna pushed 2 commits", and the second is the label of the button that
    /// shows them.
    pub fn pushed(mut self, pushed: Option<(SharedString, &'static str)>) -> Self {
        self.pushed = pushed;
        self
    }

    /// Says why it can't merge yet.
    pub fn blocked(mut self, why: Option<impl Into<SharedString>>) -> Self {
        self.blocked = why.map(Into::into);
        self
    }

    /// Says why it didn't merge.
    pub fn failed(mut self, why: Option<impl Into<SharedString>>) -> Self {
        self.failed = why.map(Into::into);
        self
    }

    /// It can still be put away meanwhile.
    pub fn merging(mut self, merging: bool) -> Self {
        self.merging = merging;
        self
    }

    /// Says that it worked, such as "Merged", until it's put away.
    pub fn done(mut self, done: Option<&'static str>) -> Self {
        self.done = done;
        self
    }

    /// The keys that cancel and that merge.
    pub fn keys(mut self, cancel: Option<SharedString>, merge: Option<SharedString>) -> Self {
        self.keys = [cancel, merge];
        self
    }

    /// Called with the index of the way to merge.
    pub fn on_method(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_method = Some(Rc::new(handler));
        self
    }

    pub fn on_show_commits(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_show_commits = Some(callback(handler));
        self
    }

    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(callback(handler));
        self
    }

    pub fn on_merge(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_merge = Some(callback(handler));
        self
    }

    fn method_control(&mut self, window: &Window) -> Option<SegmentedControl> {
        let methods = std::mem::take(&mut self.methods);
        if methods.len() < 2 {
            return None;
        }
        let id = child_id(&self.id, "method");
        let roomy = FormPanel::is_roomy(self.room, window);
        let methods = methods
            .iter()
            .map(|[name, short]| if roomy { *name } else { *short });
        let control = SegmentedControl::new(id, methods, Some(self.method));
        let control = control.fill().locked(self.merging || self.done.is_some());
        Some(
            control.when_some(self.on_method.take(), |control, handler| {
                control.on_select(move |at, window, cx| handler(at, window, cx))
            }),
        )
    }

    fn lines(&self) -> Vec<FormLine> {
        let failed: ColorRole = |colors| colors.diff_removed;
        let makes = self.makes.clone();
        let makes = makes.map(|text| FormLine::new(IconName::GitMerge, MUTED, text));
        let unsent = match self.unsent {
            0 => None,
            1 => Some("1 comment you haven't sent stays unsent".into()),
            count => Some(format!("{count} comments you haven't sent stay unsent")),
        };
        let unsent = unsent.map(|text| FormLine::new(IconName::MessageSquare, MUTED, text));
        let pushed = self.pushed.as_ref().map(|(pushed, show)| {
            FormLine::unseen_commits(pushed).button(show, &self.on_show_commits)
        });
        let why = |why: &Option<SharedString>| {
            let why = why.clone()?;
            Some(FormLine::new(IconName::CircleX, failed, why))
        };
        let lines = [makes, unsent, pushed, why(&self.blocked), why(&self.failed)];
        lines.into_iter().flatten().collect()
    }
}

/// Such as "#412 Read the timetable", in a list of them.
fn pull_row((number, title): (usize, SharedString), cx: &App) -> impl IntoElement + use<> {
    let colors = &cx.theme().colors;
    div()
        .debug_selector(|| format!("merges:{number}"))
        .flex()
        .items_center()
        .gap_2()
        .h(dp(26.))
        .child(Icon::new(IconName::GitPullRequest).color(colors.diff_added))
        .child(
            div()
                .flex_none()
                .text_color(colors.text_muted)
                .child(format!("#{number}")),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(colors.text_strong)
                .child(FadeText::new(title, |colors| colors.surface_app)),
        )
}

impl RenderOnce for MergeForm {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let stuck = self.blocked.is_some() || self.pushed.is_some();
        let methods = self.method_control(window);
        let lines = self.lines();
        let queue = self.queue.take();
        let queue = queue.map(|text| FormLine::new(IconName::GitMerge, MUTED, text).draw(cx));
        let density = cx.density();
        let pulls = std::mem::take(&mut self.pulls);
        let pulls = (pulls.len() > 1).then(|| {
            div()
                .flex_none()
                .px_2()
                .py_1()
                .rounded(density.radius_md)
                .border_1()
                .border_color(cx.theme().colors.border_subtle)
                .children(pulls.into_iter().map(|pull| pull_row(pull, cx)))
        });
        let message = self.message.map(|[title, body]| {
            let part = |input, part| {
                let focused = self.focused == Some(part);
                text_area(input, focused, cx).debug_selector(move || format!("message:{part:?}"))
            };
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(dp(6.))
                .child(part(title, MessagePart::Title).font_weight(FontWeight::MEDIUM))
                .child(part(body, MessagePart::Body))
        });
        let [cancel_keys, merge_keys] = self.keys;
        let cancel = match self.merging || self.done.is_some() {
            true => "Close",
            false => "Cancel",
        };
        let cancel = clicks(Button::new("cancel-merge", cancel), self.on_cancel);
        let label = match (self.merging, &self.failed) {
            (true, _) => "Merging",
            (false, Some(_)) => "Try again",
            (false, None) => "Merge",
        };
        let merge = Button::new("merge", label)
            .style(ButtonStyle::Primary)
            .busy(self.merging)
            .disabled(stuck && !self.merging);
        let merge = match self.done {
            Some(done) => Button::new("merge", done)
                .style(ButtonStyle::Outline)
                .outcome(Tone::Success),
            None => clicks(merge, self.on_merge).when_some(merge_keys, Button::shortcut),
        };
        FormPanel::new(self.id, "merge-form", self.title, self.room)
            .stuck(stuck || self.failed.is_some())
            .children(queue)
            .children(methods)
            .children(pulls)
            .children(message)
            .children(lines.into_iter().map(|line| line.draw(cx)))
            .buttons([cancel.when_some(cancel_keys, Button::shortcut), merge])
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
