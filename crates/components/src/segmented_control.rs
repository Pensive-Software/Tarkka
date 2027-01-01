//! A row of mutually exclusive options in a track, labeled with text or icons, with at most one
//! selected. Every option is as wide as the widest, and text too long for its option fades out. The
//! selection stretches toward a new option: its leading edge leaves first and the trailing edge
//! follows. As a notice, it's one selected option that stays still.

use std::{rc::Rc, time::Duration};

use gpui::{
    Animation, App, Div, ElementId, SharedString, Window, div, ease_out_quint, prelude::*, relative,
};
use theme::{ActiveTheme, ColorRole, IconSize, Typeset, dp};

use crate::{
    Animate, Callback, DrawnApart as _, FadeText, Icon, IconName, child_id,
    hover::{TracksHover, hover_state},
    tooltip::text_tooltip,
    transition::transition,
};

/// How long each edge of the selection takes to reach a new option.
const EDGE: Duration = Duration::from_millis(150);
/// How long the trailing edge waits after the leading one leaves.
const LAG: Duration = Duration::from_millis(60);

enum Segment {
    Text(SharedString),
    Icon(IconName),
    Labeled(IconName, ColorRole, SharedString),
}

#[derive(IntoElement)]
pub struct SegmentedControl {
    id: ElementId,
    options: Vec<Segment>,
    tooltips: Vec<SharedString>,
    selected: Option<usize>,
    compact: bool,
    small: bool,
    fill: bool,
    /// Doesn't light up under the pointer, as a notice.
    still: bool,
    locked: bool,
    hovered: Option<usize>,
    on_select: Option<Callback<usize>>,
}

impl SegmentedControl {
    /// A row tall with body text, like the other controls on a settings row.
    pub fn new(
        id: impl Into<ElementId>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: impl Into<Option<usize>>,
    ) -> Self {
        Self {
            id: id.into(),
            options: options
                .into_iter()
                .map(|option| Segment::Text(option.into()))
                .collect(),
            tooltips: Vec::new(),
            selected: selected.into(),
            compact: false,
            small: false,
            fill: false,
            still: false,
            locked: false,
            hovered: None,
            on_select: None,
        }
    }

    /// In a switch's place where there's no choice to make, says which one applies: the track
    /// filled by one selected option, with `icon` before `text`.
    pub fn notice(id: impl Into<ElementId>, icon: IconName, text: impl Into<SharedString>) -> Self {
        Self {
            options: vec![Segment::Labeled(
                icon,
                |colors| colors.text_muted,
                text.into(),
            )],
            selected: Some(0),
            fill: true,
            still: true,
            ..Self::new(id, Vec::<SharedString>::new(), None)
        }
    }

    /// Options in small text that each have an icon in a color of its own.
    pub fn labeled(
        id: impl Into<ElementId>,
        options: impl IntoIterator<Item = (IconName, ColorRole, impl Into<SharedString>)>,
        selected: impl Into<Option<usize>>,
    ) -> Self {
        let options = options.into_iter();
        let options = options.map(|(icon, color, text)| Segment::Labeled(icon, color, text.into()));
        Self {
            options: options.collect(),
            small: true,
            ..Self::new(id, Vec::<SharedString>::new(), selected)
        }
    }

    /// Options drawn as icons only, such as views of the same list. Always compact.
    pub fn icons(
        id: impl Into<ElementId>,
        icons: impl IntoIterator<Item = IconName>,
        selected: impl Into<Option<usize>>,
    ) -> Self {
        Self {
            id: id.into(),
            options: icons.into_iter().map(Segment::Icon).collect(),
            tooltips: Vec::new(),
            selected: selected.into(),
            compact: true,
            small: false,
            fill: false,
            still: false,
            locked: false,
            hovered: None,
            on_select: None,
        }
    }

    /// Stretches across its container, its options sharing the width evenly.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// Small text in a short track, for a header or a search field rather than a settings row.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// Grays out every option but the selected one, and takes no clicks.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self.still |= locked;
        self
    }

    /// Names each option in a tooltip once the pointer rests on it, which icon options need.
    pub fn tooltips(mut self, tooltips: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.tooltips = tooltips.into_iter().map(Into::into).collect();
        self
    }

    /// Called with the index of the option that was clicked.
    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SegmentedControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let change = transition(&self.id, self.selected, window, cx);
        let pointed: Vec<_> = (0..self.options.len())
            .map(|index| hover_state(&child_id(&self.id, index.to_string()), window, cx))
            .collect();
        let colors = &cx.theme().colors;
        let density = cx.density();
        let count = self.options.len().max(1) as f32;
        let group: SharedString = format!("{}-selection", self.id).into();
        let (lit_fill, lit_edge) = (colors.border_subtle, colors.text_disabled);
        // Spans the options from `start` to `end`, counted in options.
        let place = move |pill: Div, start: f32, end: f32| {
            pill.left(relative(start / count))
                .right(relative(1. - end / count))
        };
        let selection = self.selected.map(|selected| {
            let lit = self.hovered == Some(selected);
            let pill = div()
                .absolute()
                .top_0()
                .bottom_0()
                .rounded(density.radius_sm)
                .border_1()
                .border_color(if lit { lit_edge } else { colors.border })
                .bg(if lit {
                    lit_fill
                } else {
                    colors.surface_selected
                })
                .when(!self.still, |pill| {
                    pill.group_hover(group.clone(), |pill| {
                        pill.bg(lit_fill).border_color(lit_edge)
                    })
                });
            match (change.from, change.to) {
                (Some(from), Some(to)) if change.moved() => {
                    let total = EDGE + LAG;
                    let ease = ease_out_quint();
                    pill.animate(
                        change.animation_id(&self.id, "selection"),
                        Animation::new(total),
                        move |pill, delta| {
                            let elapsed = total.mul_f32(delta);
                            let progress = |since: Duration| {
                                ease(
                                    (elapsed.saturating_sub(since).as_secs_f32()
                                        / EDGE.as_secs_f32())
                                    .min(1.),
                                )
                            };
                            let (lead, trail) = (progress(Duration::ZERO), progress(LAG));
                            let (from, to) = (from as f32, to as f32);
                            let distance = to - from;
                            let (start, end) = if distance > 0. {
                                (from + distance * trail, from + 1. + distance * lead)
                            } else {
                                (from + distance * lead, from + 1. + distance * trail)
                            };
                            place(pill, start, end)
                        },
                    )
                    .into_any_element()
                }
                _ => place(pill, selected as f32, selected as f32 + 1.).into_any_element(),
            }
        });
        let on_select = self.on_select.filter(|_| !self.locked);
        let mut tooltips = self.tooltips.into_iter();
        let segments = self.options.into_iter().enumerate().map(|(index, option)| {
            let tooltip = tooltips.next();
            let selected = self.selected == Some(index);
            let hovered = !selected && self.hovered == Some(index);
            let pointed = pointed[index].clone();
            let under_pointer = self.hovered == Some(index) || *pointed.read(cx);
            let background: ColorRole = match (selected, under_pointer && !self.still) {
                (true, true) => |colors| colors.border_subtle,
                (true, false) => |colors| colors.surface_selected,
                (false, true) => |colors| colors.surface_hover,
                (false, false) => |colors| colors.surface_app,
            };
            let label = |text| FadeText::new(text, background).whole_in_tooltip("label");
            let text_color = match (selected, self.locked, hovered) {
                (true, ..) => colors.text_strong,
                (false, true, _) => colors.text_disabled,
                (false, false, true) => colors.text,
                (false, false, false) => colors.text_muted,
            };
            let segment = div()
                .id(index)
                .track_hover(pointed)
                .flex()
                .items_center()
                .justify_center()
                .h_full()
                .rounded(density.radius_sm)
                .when(selected, |segment| segment.group(group.clone()))
                .when(hovered, |segment| segment.bg(colors.surface_hover))
                .when(!selected && !self.locked, |segment| {
                    segment
                        .hover(|segment| segment.bg(colors.surface_hover).text_color(colors.text))
                });
            let state = if selected { "selected" } else { "segment" };
            match option {
                Segment::Labeled(icon, color, text) => segment
                    .debug_selector(|| format!("segment:{text}"))
                    .when_else(
                        self.small,
                        |segment| segment.gap_1p5().px_1p5(),
                        |segment| segment.gap_2().px_2p5(),
                    )
                    .text_color(text_color)
                    .child(Icon::new(icon).size(IconSize::Small).color(
                        match self.locked && !selected {
                            true => text_color,
                            false => color(colors),
                        },
                    ))
                    .child(label(text)),
                Segment::Text(text) => segment
                    .debug_selector(|| format!("{state}:{text}"))
                    .when_else(
                        self.compact,
                        |segment| segment.px_2(),
                        |segment| segment.min_w(dp(64.)).px_2p5(),
                    )
                    .text_color(text_color)
                    .child(label(text)),
                Segment::Icon(icon) => segment
                    .when_some(tooltip.as_ref(), |segment, tooltip| {
                        segment.debug_selector(|| format!("{state}:{tooltip}"))
                    })
                    .w(dp(24.))
                    .child(Icon::new(icon).size(IconSize::Medium).color(if selected {
                        colors.text_strong
                    } else if hovered {
                        colors.text
                    } else {
                        colors.text_faint
                    })),
            }
            .when_some(tooltip, |option, tooltip| {
                option.with_tooltip(text_tooltip(tooltip))
            })
            .when_some(on_select.clone(), |option, handler| {
                option.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    handler(index, window, cx)
                })
            })
        });
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .when(self.fill, |track| track.w_full())
            .p_0p5()
            .rounded(density.radius_md)
            .border_1()
            .border_color(colors.border_subtle)
            .bg(colors.surface_app)
            .when_else(
                self.compact,
                |track| track.typeset(density.small).h(dp(26.)),
                |track| track.typeset(density.body).h(density.row_height),
            )
            .when(self.small, |track| track.typeset(density.small))
            .child(
                div()
                    .relative()
                    .grid()
                    .grid_cols(count as u16)
                    .h_full()
                    .when(self.fill, |grid| grid.w_full())
                    .children(selection)
                    .children(segments),
            )
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
