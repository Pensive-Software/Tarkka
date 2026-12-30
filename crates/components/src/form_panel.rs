//! The frame of a form that floats over a page, whose body scrolls over its buttons, and the lines it
//! says things in.

use gpui::{
    AnyElement, App, ElementId, FontWeight, Pixels, ScrollHandle, SharedString, Size, Window,
    canvas, div, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, HAIRLINE, IconSize, Shadow, Typeset, dp};

use crate::{
    Button, ButtonRow, ButtonStyle, Callback, Icon, IconName, child_id,
    fade_text::{Edge, paint_fade},
};

const WIDTH: Dp = dp(440.);
const PADDING: Dp = dp(12.);
const ROOMY: Dp = dp(420.);

/// The children are its body.
#[derive(IntoElement)]
pub(crate) struct FormPanel {
    id: ElementId,
    selector: &'static str,
    title: SharedString,
    room: Size<Pixels>,
    stuck: bool,
    body: Vec<AnyElement>,
    buttons: Vec<Button>,
}

impl FormPanel {
    /// It's never larger than `room`. Tests find it by `selector`.
    pub fn new(
        id: ElementId,
        selector: &'static str,
        title: impl Into<SharedString>,
        room: Size<Pixels>,
    ) -> Self {
        Self {
            id,
            selector,
            title: title.into(),
            room,
            stuck: false,
            body: Vec::new(),
            buttons: Vec::new(),
        }
    }

    fn width(room: Size<Pixels>, window: &Window) -> Pixels {
        WIDTH.to_pixels(window.rem_size()).min(room.width)
    }

    /// Whether three choices next to each other fit in `room` by their full names.
    pub fn is_roomy(room: Size<Pixels>, window: &Window) -> bool {
        Self::width(room, window) >= ROOMY.to_pixels(window.rem_size())
    }

    /// Whether something stands in its way. That goes last in the body, where a short window wouldn't
    /// show it, so the body scrolls there once.
    pub fn stuck(mut self, stuck: bool) -> Self {
        self.stuck = stuck;
        self
    }

    pub fn buttons(mut self, buttons: impl IntoIterator<Item = Button>) -> Self {
        self.buttons = buttons.into_iter().collect();
        self
    }
}

impl ParentElement for FormPanel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

/// Something to know before going ahead.
pub(crate) struct FormLine {
    icon: IconName,
    color: ColorRole,
    text: SharedString,
    button: Option<Button>,
}

impl FormLine {
    pub fn new(icon: IconName, color: ColorRole, text: impl Into<SharedString>) -> Self {
        Self {
            icon,
            color,
            text: text.into(),
            button: None,
        }
    }

    /// `pushed` is such as "ragna pushed 2 commits".
    pub fn unseen_commits(pushed: &str) -> Self {
        Self::new(
            IconName::GitCommitHorizontal,
            |colors| colors.diff_modified,
            format!("{pushed} you haven't seen"),
        )
    }

    /// Leaves it out when there's nothing to handle it.
    pub fn button(mut self, label: &'static str, handler: &Option<Callback<()>>) -> Self {
        self.button = handler.clone().map(|handler| {
            let button = Button::new(label, label).style(ButtonStyle::Quiet).small();
            clicks(button, Some(handler))
        });
        self
    }

    pub fn draw(self, cx: &App) -> impl IntoElement + use<> {
        let line = dp(24.);
        let icon = Icon::new(self.icon)
            .size(IconSize::Medium)
            .color((self.color)(&cx.theme().colors));
        let text = cx.density().small;
        div()
            .flex()
            .gap_2()
            .typeset(text)
            .child(div().flex().flex_none().items_center().h(line).child(icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py((line - text.line_height) / 2.)
                    .child(self.text),
            )
            .children(self.button)
    }
}

pub(crate) fn clicks(button: Button, handler: Option<Callback<()>>) -> Button {
    button.when_some(handler, |button, handler| {
        button.on_click(move |window, cx| handler((), window, cx))
    })
}

/// What the body keeps between frames.
#[derive(Default)]
struct Kept {
    scroll: ScrollHandle,
    stuck: bool,
}

impl RenderOnce for FormPanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = Self::width(self.room, window);
        let inside = width - HAIRLINE * 2. - (PADDING * 2.).to_pixels(window.rem_size());
        let kept = window.use_keyed_state(child_id(&self.id, "kept"), cx, |_, _| Kept::default());
        let scroll = kept.update(cx, |kept, _| {
            if self.stuck && !kept.stuck {
                kept.scroll.scroll_to_bottom();
            }
            kept.stuck = self.stuck;
            kept.scroll.clone()
        });
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let background = colors.surface_app;
        let fade = canvas(|_, _, _| {}, {
            let scroll = scroll.clone();
            move |bounds, _, window, _| {
                if scroll.offset().y > HAIRLINE - scroll.max_offset().y {
                    paint_fade(bounds, Edge::Bottom, background, window);
                }
            }
        });
        let title = div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_strong)
            .child(self.title);
        let body = div()
            .id(child_id(&self.id, "body"))
            .flex()
            .flex_col()
            .min_h_0()
            .gap(dp(10.))
            .p(PADDING)
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(title)
            .children(self.body);
        div()
            .id(self.id)
            .debug_selector(|| self.selector.into())
            .flex()
            .flex_col()
            .w(width)
            .max_h(self.room.height)
            .overflow_hidden()
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.control_outline)
            .bg(background)
            .shadow(Shadow::Medium.layers(cx))
            .font_family(theme.fonts.ui.clone())
            .typeset(density.body)
            .text_color(colors.text)
            .whitespace_normal()
            .occlude()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(body)
                    .child(fade.absolute().inset_0()),
            )
            .child(
                div()
                    .flex_none()
                    .px(PADDING)
                    .py(dp(9.))
                    .border_t_1()
                    .border_color(colors.control_outline)
                    .bg(colors.surface_panel)
                    .child(ButtonRow::new(inside, [], self.buttons)),
            )
    }
}
