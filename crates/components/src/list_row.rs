//! One row of a list or tree: indent guides, a disclosure arrow, a leading mark, a label and
//! trailing content, with hover and selected states. It's drawn for a panel, whose fill a label too
//! long for the row fades into. Every level of a tree steps in by one arrow
//! and its gap, so a child starts one slot in from its parent.

mod highlight;

use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, HighlightStyle, HoverListenerMode, MouseButton, Pixels, Point,
    SharedString, StrikethroughStyle, Window, deferred, div, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Density, Dp, HAIRLINE, Typeset, dp};

pub use self::highlight::{ListRowHighlight, RowPlace};
use crate::{Callback, FadeText, Icon, IconName, Tone, callback, hover::hover_state};

#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    depth: usize,
    guides: bool,
    narrow: bool,
    disclosure: Option<Disclosure>,
    leading: Option<AnyElement>,
    label: SharedString,
    field: Option<Field>,
    detail: Option<SharedString>,
    crossed_out: bool,
    label_color: Option<ColorRole>,
    muted: bool,
    dimmed: bool,
    size: Size,
    trailing: Option<AnyElement>,
    below: Option<AnyElement>,
    selected: bool,
    without_fill: bool,
    hovered: bool,
    on_click: Option<Callback<usize>>,
    on_secondary_click: Option<Callback<Point<Pixels>>>,
    on_disclosure: Option<Callback<()>>,
    on_hover: Option<Callback<bool>>,
}

/// A field shown in place of the label, outlined in its tone.
struct Field {
    field: AnyElement,
    tone: Tone,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Normal,
    Large,
}

/// What fills the arrow's slot.
#[derive(Clone, Copy)]
enum Disclosure {
    Arrow { open: bool },
    Space,
}

impl ListRow {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            depth: 0,
            guides: true,
            narrow: false,
            disclosure: None,
            leading: None,
            label: label.into(),
            field: None,
            detail: None,
            crossed_out: false,
            label_color: None,
            muted: false,
            dimmed: false,
            size: Size::Normal,
            trailing: None,
            below: None,
            selected: false,
            without_fill: false,
            hovered: false,
            on_click: None,
            on_secondary_click: None,
            on_disclosure: None,
            on_hover: None,
        }
    }

    /// A disclosure arrow, and the size a leading mark is centered in: half a row, so it shrinks
    /// with the density.
    pub(crate) fn mark(density: &Density) -> Dp {
        density.row_height / 2.
    }

    /// The slot an arrow or a leading mark takes, with its gap to what follows, and how far each
    /// level of a tree steps in: 20 dp in Calm and 16 in Dense.
    pub fn step(density: &Density) -> Dp {
        density.row_height - dp(8.)
    }

    /// How far each level of a [`Self::narrow`] list steps in.
    fn narrow_level(density: &Density) -> Dp {
        Self::step(density) - dp(4.)
    }

    /// Where the guide nearest a row `depth` levels into a narrow list is, from the row's edge. The
    /// outermost rows are on no guide, so theirs is that edge.
    fn innermost_guide(depth: usize, density: &Density) -> Dp {
        match depth.checked_sub(1) {
            None => dp(0.),
            Some(outside) => {
                let outside = Self::narrow_level(density) * outside as f32;
                dp(8.) + outside + Self::mark(density) / 2.
            }
        }
    }

    /// How many levels in, each one step.
    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// A line under each ancestor's arrow. On by default.
    pub fn guides(mut self, guides: bool) -> Self {
        self.guides = guides;
        self
    }

    /// Steps each level in by less and brightens the guides, for a list in a narrow sidebar.
    pub fn narrow(mut self) -> Self {
        self.narrow = true;
        self
    }

    /// An arrow before the leading mark, pointing down when `open`.
    pub fn disclosure(mut self, open: bool) -> Self {
        self.disclosure = Some(Disclosure::Arrow { open });
        self
    }

    /// The arrow's slot left empty, so a file's leading mark lines up with its sibling folders'.
    pub fn disclosure_space(mut self) -> Self {
        self.disclosure = Some(Disclosure::Space);
        self
    }

    /// A mark before the label, such as a status ring or an icon, centered in one step.
    pub fn leading(mut self, leading: impl IntoElement) -> Self {
        self.leading = Some(leading.into_any_element());
        self
    }

    /// `field` in an outline in place of the label, such as for naming a new file. A neutral
    /// `tone` draws the focus outline, and the others say how what was typed went.
    pub fn field(mut self, field: impl IntoElement, tone: Tone) -> Self {
        self.field = Some(Field {
            field: field.into_any_element(),
            tone,
        });
        self
    }

    /// Said after the label in faint text, such as the folder a file is in.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Draws a line through the label, such as for a deleted file.
    pub fn crossed_out(mut self, crossed_out: bool) -> Self {
        self.crossed_out = crossed_out;
        self
    }

    /// The label's color, such as a file's Git status, unless the row is dimmed.
    pub fn label_color(mut self, color: ColorRole) -> Self {
        self.label_color = Some(color);
        self
    }

    /// A taller row, for a short list that has a panel to itself.
    pub fn large(mut self) -> Self {
        self.size = Size::Large;
        self
    }

    /// The label in `text_muted` unless the row is selected, such as for folders.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// The label and arrow in `text_disabled`, for what `.gitignore` leaves out.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }

    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }

    /// Shown under the label and drawn above every pane, such as a tooltip.
    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below = Some(below.into_any_element());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Leaves the selected row's fill to a [`ListRowHighlight`] under it, which slides.
    pub fn without_fill(mut self) -> Self {
        self.without_fill = true;
        self
    }

    /// Shows the hover state without a pointer, for mocks.
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    /// Called with the click count, so a view can act on the second click.
    pub fn on_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Called with the pointer's place in the window when the row is right-clicked, such as to
    /// open a context menu there.
    pub fn on_secondary_click(
        mut self,
        handler: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_secondary_click = Some(Rc::new(handler));
        self
    }

    /// Called when the arrow is clicked, instead of the row's own click.
    pub fn on_disclosure(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_disclosure = Some(callback(handler));
        self
    }

    /// Called when the pointer enters or leaves the row.
    pub fn on_hover(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ListRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pointed = hover_state(&self.id, window, cx);
        let hovered = self.hovered || *pointed.read(cx);
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let (height, text) = match self.size {
            Size::Normal => (density.row_height, density.body),
            Size::Large => (density.row_height + dp(6.), density.body),
        };
        let (mark, step) = match self.size {
            Size::Large => (height / 2., height - dp(8.)),
            _ => (Self::mark(density), Self::step(density)),
        };
        let label_color = match self.label_color {
            _ if self.dimmed => colors.text_disabled,
            Some(color) => color(colors),
            None if self.selected => colors.text_strong,
            None if self.muted => colors.text_muted,
            None => colors.text,
        };
        let (level, guide) = match self.narrow {
            true => (Self::narrow_level(density), colors.control_outline),
            false => (step, colors.border_subtle),
        };
        let slots = usize::from(self.disclosure.is_some()) + usize::from(self.leading.is_some());
        let label_start = level * self.depth as f32 + step * slots as f32;
        let slot = || div().flex().flex_none().items_center().w(step);

        let named = self.label.clone();
        let selected = self.selected;
        div()
            .id(self.id)
            .debug_selector(|| format!("row:{named}"))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(height)
            .px_2()
            .rounded(density.radius_md)
            .map(|row| {
                if self.selected {
                    row.when(!self.without_fill, |row| row.bg(colors.surface_selected))
                } else if self.hovered {
                    row.bg(colors.surface_hover)
                } else {
                    row.hover(|row| row.bg(colors.surface_hover))
                }
            })
            .child(
                div()
                    .relative()
                    .flex_none()
                    .self_stretch()
                    .w(level * self.depth as f32)
                    .when(self.guides, |indent| {
                        indent.children((0..self.depth).map(|nth| {
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(level * nth as f32 + mark / 2.)
                                .w(HAIRLINE)
                                .bg(guide)
                        }))
                    }),
            )
            .children(self.disclosure.map(|disclosure| {
                let Disclosure::Arrow { open } = disclosure else {
                    return slot().into_any_element();
                };
                let arrow = slot().id("disclosure").child(
                    Icon::new(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .exact_size(mark)
                    .color(if self.dimmed {
                        colors.text_disabled
                    } else {
                        colors.text_faint
                    }),
                );
                match self.on_disclosure.clone() {
                    Some(handler) => arrow
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            handler((), window, cx)
                        })
                        .into_any_element(),
                    None => arrow.into_any_element(),
                }
            }))
            .children(self.leading.map(|leading| {
                slot().child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(mark)
                        .child(leading),
                )
            }))
            .child(
                div()
                    .when(selected, |label| {
                        label.debug_selector(|| format!("row-selected:{named}"))
                    })
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .typeset(text)
                    .text_color(label_color)
                    .map(|label| match self.field {
                        Some(Field { field, tone }) => label.child(
                            div()
                                .flex()
                                .items_center()
                                .h(height - dp(6.))
                                .px_1p5()
                                .rounded(density.radius_sm)
                                .border_1()
                                .border_color(match tone {
                                    Tone::Neutral => colors.border_focus,
                                    tone => tone.outline(colors),
                                })
                                .bg(colors.surface_app)
                                .text_color(colors.text_strong)
                                .child(field),
                        ),
                        None => {
                            let end = self.label.len();
                            let text: SharedString = match self.detail {
                                Some(detail) => format!("{}  {detail}", self.label).into(),
                                None => self.label,
                            };
                            let detail = (end < text.len())
                                .then(|| (end..text.len(), colors.faint_text(selected).into()));
                            let crossed_out = self.crossed_out.then(|| {
                                let line = StrikethroughStyle {
                                    thickness: HAIRLINE,
                                    color: None,
                                };
                                let style = HighlightStyle {
                                    strikethrough: Some(line),
                                    ..HighlightStyle::default()
                                };
                                (0..end, style)
                            });
                            let highlights = crossed_out.into_iter().chain(detail);
                            let background: ColorRole = match (selected, hovered) {
                                (true, _) => |colors| colors.surface_selected,
                                (false, true) => |colors| colors.surface_hover,
                                (false, false) => |colors| colors.surface_panel,
                            };
                            label.child(FadeText::new(text, background).highlights(highlights))
                        }
                    }),
            )
            .children(
                self.trailing
                    .map(|trailing| div().flex_none().ml_2().child(trailing)),
            )
            .children(self.below.map(|below| {
                div()
                    .absolute()
                    .top_full()
                    .left(dp(8.) + label_start - dp(2.))
                    .mt_0p5()
                    .child(deferred(below).priority(1))
            }))
            .when_some(self.on_click, |row, handler| {
                row.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event.click_count(), window, cx)
                })
            })
            .when_some(self.on_secondary_click, |row, handler| {
                row.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    handler(event.position, window, cx)
                })
            })
            .map(|row| match self.on_hover {
                // GPUI otherwise counts a key press as the pointer leaving, which would close a
                // tooltip the moment its own shortcut is pressed.
                Some(_) => row.hover_listener_mode(HoverListenerMode::InputModalityIndependent),
                None => row,
            })
            .on_hover(move |over, window, cx| {
                pointed.update(cx, |pointed, cx| {
                    *pointed = *over;
                    cx.notify();
                });
                if let Some(handler) = &self.on_hover {
                    handler(*over, window, cx)
                }
            })
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
