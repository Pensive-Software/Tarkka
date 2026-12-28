//! Why something couldn't be read, in its place: a card with a row for each way to solve it, or a
//! plain notice when there's no way to.

use gpui::{App, ElementId, FontWeight, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, Typeset, dp};

use crate::{
    Button, ButtonStyle, Callback, CopyButton, Icon, IconButton, IconName, Spinner, callback,
    child_id, error_text::ErrorText,
};

const WIDEST: Dp = dp(640.);
/// The narrowest a way's name gets beside its command. In less room the command goes under it.
const NAME: Dp = dp(200.);
/// The narrowest text gets beside a button in a narrow card. In less room the button goes under it.
const TEXT: Dp = dp(100.);
const CARD: &str = "problem";

#[derive(IntoElement)]
pub struct Problem {
    id: ElementId,
    title: SharedString,
    why: Option<Why>,
    mark: (IconName, ColorRole),
    retry: Option<IconButton>,
    ways: Vec<Way>,
    note: Option<SharedString>,
    narrow: bool,
    in_panel: bool,
}

enum Why {
    /// In Tarkka's own words.
    Told(SharedString),
    /// Word for word from a program.
    Error(SharedString),
}

impl Problem {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            why: None,
            mark: (IconName::CircleX, |colors| colors.diff_removed),
            retry: None,
            ways: Vec::new(),
            note: None,
            narrow: false,
            in_panel: false,
        }
    }

    /// Says why in Tarkka's own words.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.why = Some(Why::Told(detail.into()));
        self
    }

    /// Says why as a program did, word for word.
    pub fn error(mut self, error: impl Into<SharedString>) -> Self {
        self.why = Some(Why::Error(error.into()));
        self
    }

    /// Leads the notice with `icon` instead of an error's mark. A card has neither.
    pub fn mark(mut self, icon: IconName, color: ColorRole) -> Self {
        self.mark = (icon, color);
        self
    }

    /// Adds a button that tries again, which calls `handler`.
    pub fn on_retry(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let retry = IconButton::new(child_id(&self.id, "retry"), IconName::RefreshCw);
        self.retry = Some(retry.tooltip("Try again").on_click(handler));
        self
    }

    /// Adds a way to solve it, which makes it a card.
    pub fn way(mut self, way: Way) -> Self {
        self.ways.push(way);
        self
    }

    /// Goes under the card, for a way that has nothing to click.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// For a window where a word hardly fits.
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }

    /// Draws a card's ways narrow, for a side panel. A notice has room enough there.
    pub fn in_panel(mut self) -> Self {
        self.in_panel = true;
        self
    }
}

/// One way to solve a [`Problem`].
pub struct Way {
    icon: IconName,
    name: SharedString,
    about: Option<SharedString>,
    busy: bool,
    command: Option<Command>,
    button: Option<Button>,
}

struct Command {
    text: SharedString,
    /// What the button that runs it says.
    run: Option<(SharedString, Callback<()>)>,
}

impl Way {
    pub fn new(icon: IconName, name: impl Into<SharedString>) -> Self {
        Self {
            icon,
            name: name.into(),
            about: None,
            busy: false,
            command: None,
            button: None,
        }
    }

    /// What helps someone pick this way over another, or where it stands.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }

    /// Shows a spinner in place of its icon.
    pub fn busy(mut self) -> Self {
        self.busy = true;
        self
    }

    /// Shows the command it takes, with a button that copies it.
    pub fn command(mut self, command: impl Into<SharedString>) -> Self {
        let text = command.into();
        self.command = Some(Command { text, run: None });
        self
    }

    /// Adds a button to its command that runs it in a terminal by calling `handler`.
    pub fn on_run(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        if let Some(command) = &mut self.command {
            command.run = Some((label.into(), callback(handler)));
        }
        self
    }

    /// For a way that isn't a command.
    pub fn button(mut self, button: Button) -> Self {
        self.button = Some(button);
        self
    }

    fn draw(self, id: ElementId, narrow: bool, cx: &App) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let icon = match self.busy {
            true => Spinner::new(child_id(&id, "busy"))
                .size(IconSize::Medium)
                .into_any_element(),
            false => Icon::new(self.icon)
                .size(IconSize::Medium)
                .color(colors.text_muted)
                .into_any_element(),
        };
        let named = div()
            .flex()
            .items_center()
            .gap_3()
            .flex_grow(1.)
            .flex_basis(if narrow { TEXT } else { NAME })
            .min_w_0()
            .when(!narrow || self.busy, |named| {
                named.child(div().flex_none().child(icon))
            })
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .typeset(density.body)
                            .text_color(colors.text_strong)
                            .child(self.name),
                    )
                    .children(self.about.map(|about| {
                        div()
                            .typeset(density.small)
                            .text_color(colors.text_muted)
                            .child(about)
                    })),
            );
        let command = self.command.map(|command| match narrow {
            true => command.draw_narrow(&id, cx).into_any_element(),
            false => command.draw_wide(&id, cx).into_any_element(),
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_3()
            .gap_y_2()
            .when_else(narrow, |way| way.p_2p5(), |way| way.px_4().py(dp(11.)))
            .border_t_1()
            .border_color(colors.border_subtle)
            .child(named)
            .children(command)
            .children(self.button.map(|button| button.narrow(narrow)))
    }
}

impl Command {
    /// The button goes under the command when both don't fit on a line.
    fn draw_wide(self, id: &ElementId, cx: &App) -> impl IntoElement + use<> {
        let run = self.run.map(|(label, run)| {
            Button::new(child_id(id, "run"), label)
                .icon(IconName::SquareTerminal)
                .style(ButtonStyle::Outline)
                .on_click(move |window, cx| run((), window, cx))
        });
        div()
            .flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap_x_3()
            .gap_y_2()
            .child(
                command_box(cx)
                    .min_w_0()
                    // A one-line command gets a box 28 px tall, the height of the button that runs it.
                    .py(dp(1.))
                    .child(command_text(&self.text, cx))
                    .child(CopyButton::new(child_id(id, "copy"), self.text).with_tooltip()),
            )
            .children(run)
    }

    /// The box is as wide as the card, with the buttons that copy and run the command inside it.
    fn draw_narrow(self, id: &ElementId, cx: &App) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let run = self.run.map(|(label, run)| {
            let button = IconButton::new(child_id(id, "run"), IconName::Play)
                .on_raised()
                .tooltip(label)
                .on_click(move |window, cx| run((), window, cx));
            div()
                .pl_0p5()
                .border_l_1()
                .border_color(colors.border)
                .child(button)
        });
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_0p5()
            .child(CopyButton::new(child_id(id, "copy"), self.text.clone()).with_tooltip())
            .children(run);
        command_box(cx)
            .flex_wrap()
            .justify_end()
            .w_full()
            .child(command_text(&self.text, cx).flex_grow(1.).flex_basis(TEXT))
            .child(buttons)
    }
}

/// Has the same fill and line as the box `Prose` draws around code in a sentence.
fn command_box(cx: &App) -> gpui::Div {
    let colors = &cx.theme().colors;
    div()
        .flex()
        .items_center()
        .p_0p5()
        .rounded(cx.density().radius_md)
        .border_1()
        .border_color(colors.control_outline)
        .bg(colors.surface_panel)
}

/// Each word of `command` is an element of its own, so a long command wraps only between words. As a
/// single text, `--global` could wrap after its dashes.
fn command_text(command: &SharedString, cx: &App) -> gpui::Div {
    let selector = format!("command:{command}");
    let words = command.split_inclusive(' ').map(str::to_owned);
    div()
        .debug_selector(|| selector)
        .min_w_0()
        .px_1p5()
        .font_family(cx.theme().fonts.code.clone())
        .typeset(cx.density().small)
        .text_color(cx.theme().colors.text)
        .child(div().flex().flex_wrap().min_w_0().children(words))
}

impl RenderOnce for Problem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let title = div()
            .min_w_0()
            .typeset(density.body)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_strong)
            .child(self.title);
        let why = self.why.map(|why| {
            let why = match why {
                Why::Told(why) => why.into_any_element(),
                Why::Error(why) => ErrorText(why).into_any_element(),
            };
            div()
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(why)
        });
        let problem = div()
            .id(self.id.clone())
            .flex()
            .flex_col()
            .w_full()
            .max_w(WIDEST);
        if self.ways.is_empty() {
            let (icon, color) = self.mark;
            let icon = Icon::new(icon).size(IconSize::Large).color(color(colors));
            // The icon and the button go beside the title's first line.
            let icon = div()
                .flex()
                .flex_none()
                .items_center()
                .h(dp(24.))
                .child(icon);
            let title = title.py(dp(1.));
            let line = div().flex().items_start().gap_x_2();
            let line = match self.narrow {
                true => line.flex_wrap().child(title.flex_grow(1.).flex_basis(TEXT)),
                false => line.child(icon).child(title),
            };
            let line = line.children(self.retry);
            return problem.gap_1().child(line).children(why);
        }
        let narrow = self.narrow || self.in_panel;
        let retry = self.retry.map(|retry| {
            div()
                .flex_none()
                .opacity(0.5)
                .group_hover(CARD, |retry| retry.opacity(1.))
                .child(retry.on_raised())
        });
        let top = div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_x_2()
            .when_else(narrow, |top| top.p_2p5(), |top| top.px_4().py_3())
            .child(
                div()
                    .flex_grow(1.)
                    .flex_basis(TEXT)
                    .min_w_0()
                    .child(title)
                    .children(why),
            )
            .children(retry);
        let id = self.id;
        let ways = self.ways.into_iter().enumerate();
        let ways = ways.map(|(at, way)| way.draw(child_id(&id, format!("way-{at}")), narrow, cx));
        let card = div()
            .group(CARD)
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface_panel)
            .child(top)
            .children(ways);
        problem.gap_2().child(card).children(self.note.map(|note| {
            div()
                .typeset(density.small)
                .text_color(colors.text_faint)
                .child(note)
        }))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
