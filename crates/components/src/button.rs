//! A labeled button in one of a few emphases, or as a warning that it discards work, that can show
//! its work running.

use gpui::{App, ElementId, FontWeight, Hsla, SharedString, Window, div, prelude::*};
use strum::{IntoStaticStr, VariantArray};
use theme::{ActiveTheme, ColorRole, Dp, HAIRLINE, IconSize, ThemeColors, Typeset, dp};

use crate::{
    Callback, DrawnApart as _, Icon, IconName, OnClick as _, Spinner, callback, outcome,
    title_bar::nested, tooltip::tooltip_with_keys,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, VariantArray, IntoStaticStr)]
pub enum ButtonStyle {
    /// The brightest fill, for the one action a screen is for.
    Primary,
    /// Everyday actions.
    #[default]
    Secondary,
    /// Emphasis without a bright fill, so the button doesn't outshine content.
    Outline,
    /// The accent blue.
    Accent,
    /// A faint accent fill and edge, for actions on an accent-tinted surface such as a fold.
    Tinted,
    /// An outline with nothing in it, for actions repeated down a page.
    Quiet,
    /// No box until the pointer is on it, for a way to somewhere rather than an action. It blends in on
    /// `surface_app`.
    Bare,
    /// The removed red on its edge and label, for an action that discards work.
    Danger,
}

struct Tone {
    fill: Hsla,
    hover: Hsla,
    border: Hsla,
    label: Hsla,
    divider: Hsla,
    hint: Hsla,
}

impl ButtonStyle {
    fn tone(self, colors: &ThemeColors) -> Tone {
        match self {
            ButtonStyle::Primary => Tone {
                fill: colors.button_primary,
                hover: colors.text,
                border: colors.button_primary,
                label: colors.surface_app,
                divider: colors.text_muted,
                hint: colors.text_disabled,
            },
            ButtonStyle::Secondary => Tone {
                fill: colors.surface_raised,
                hover: colors.surface_selected,
                border: colors.border_subtle,
                label: colors.text,
                divider: colors.border,
                hint: colors.text_faint,
            },
            ButtonStyle::Outline => Tone {
                fill: colors.surface_raised,
                hover: colors.surface_selected,
                border: colors.text_muted,
                label: colors.text_strong,
                divider: colors.border,
                hint: colors.text_faint,
            },
            ButtonStyle::Accent => Tone {
                fill: colors.accent_solid,
                hover: colors.accent_solid_hover,
                border: colors.accent_solid,
                label: colors.accent_label,
                divider: colors.accent_border,
                hint: colors.accent_label,
            },
            ButtonStyle::Tinted => Tone {
                fill: colors.accent_tint,
                hover: colors.accent_tint_hover,
                border: colors.accent_border,
                label: colors.accent_fg,
                divider: colors.accent_border,
                hint: colors.accent_fg,
            },
            ButtonStyle::Quiet => Tone {
                fill: colors.surface_app,
                hover: colors.surface_selected,
                border: colors.control_outline,
                label: colors.text_muted,
                divider: colors.border,
                hint: colors.text_faint,
            },
            ButtonStyle::Bare => Tone {
                fill: colors.surface_app,
                hover: colors.surface_hover,
                border: colors.surface_app,
                label: colors.text,
                divider: colors.border,
                hint: colors.text_faint,
            },
            ButtonStyle::Danger => Tone {
                fill: colors.surface_raised,
                hover: colors.surface_selected,
                border: colors.error_outline,
                label: colors.diff_removed,
                divider: colors.border,
                hint: colors.text_faint,
            },
        }
    }
}

/// Where a button sits in a [`ButtonGroup`](crate::ButtonGroup): only the group's outer ends
/// are rounded, and neighbors share the edge between them.
#[derive(Clone, Copy)]
pub(crate) struct Joined {
    pub(crate) first: bool,
    pub(crate) last: bool,
    /// Whether it draws the edge it shares with the next one.
    pub(crate) edge: bool,
}

#[derive(Clone, IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    style: ButtonStyle,
    icon: Option<IconName>,
    icon_color: Option<ColorRole>,
    shortcut: Option<SharedString>,
    count: Option<usize>,
    tooltip: Option<(SharedString, Option<SharedString>)>,
    small: bool,
    wraps: bool,
    pub(crate) disabled: bool,
    pub(crate) busy: bool,
    outcome: crate::Tone,
    done: Option<(SharedString, bool)>,
    hovered: bool,
    pub(crate) joined: Option<Joined>,
    corner_radius: Option<Dp>,
    on_click: Option<Callback<()>>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            style: ButtonStyle::default(),
            icon: None,
            icon_color: None,
            shortcut: None,
            count: None,
            tooltip: None,
            small: false,
            wraps: false,
            disabled: false,
            busy: false,
            outcome: crate::Tone::Neutral,
            done: None,
            hovered: false,
            joined: None,
            corner_radius: None,
            on_click: None,
        }
    }

    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.style = style;
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Picks the icon's color role, where the label's own wouldn't say what the icon means, such
    /// as the red of an X that undoes something.
    pub fn icon_color(mut self, color: ColorRole) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// The keys that press it, shown inside after a divider so they read as this button's.
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    /// How many things it's about, after its label.
    pub fn count(mut self, count: Option<usize>) -> Self {
        self.count = count;
        self
    }

    /// What it does, for a button with no label, or the keys that press it where they'd be too much
    /// inside.
    pub fn tooltip(mut self, text: impl Into<SharedString>, keys: Option<SharedString>) -> Self {
        self.tooltip = Some((text.into(), keys));
        self
    }

    /// The same button for where there's no room for its keys.
    pub(crate) fn without_shortcut(mut self) -> Self {
        self.shortcut = None;
        self
    }

    /// 24 px tall instead of 28.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// For where there's hardly any room: leaves its icon out, and breaks its label over lines.
    pub fn narrow(mut self, narrow: bool) -> Self {
        if narrow {
            self.icon = None;
            self.wraps = true;
        }
        self
    }

    /// Grayed out, without its shortcut, and ignoring clicks.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Running what it started: a spinner in place of its icon, and clicks ignored, without
    /// graying out. The label should say what's running, such as "Committing…".
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// How its last use went, shown on it for a moment: its outline takes the tone's hue, and a
    /// success or failure shows the tone's mark in place of its icon. The label should say what
    /// happened, such as "Pushed".
    pub fn outcome(mut self, outcome: crate::Tone) -> Self {
        self.outcome = outcome;
        self
    }

    /// Says `words` with a success's look while `shown`, over its label and icon, so it keeps their
    /// size. The words and their check mark have to fit in that.
    pub fn done(mut self, words: impl Into<SharedString>, shown: bool) -> Self {
        self.done = Some((words.into(), shown));
        self
    }

    /// Rounds its top right corner by `radius` where that's rounder than its own, for in the
    /// window's corner.
    pub fn corner_radius(mut self, radius: Option<Dp>) -> Self {
        self.corner_radius = radius;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let bare = self.label.is_empty() && self.count.is_none();
        let named = match &self.tooltip {
            Some((text, _)) if self.label.is_empty() => text.clone(),
            _ => self.label.clone(),
        };
        let named = match self.count {
            Some(count) => format!("{named} {count}").into(),
            None => named,
        };
        let (named, outcome) = match &self.done {
            Some((words, true)) => (words.clone(), crate::Tone::Success),
            _ => (named, self.outcome),
        };
        let unlabeled = self.label.is_empty();
        let size = cx.density().small;
        let label = match self.wraps {
            true => div().min_w_0().child(self.label).into_any_element(),
            false => outcome::label(
                &self.id,
                self.label,
                self.outcome,
                size,
                FontWeight::MEDIUM,
                window,
                cx,
            ),
        };
        let mark = outcome::mark(self.outcome, IconSize::Small, cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let tone = self.style.tone(colors);
        let (fill, border, text) = if self.disabled {
            (
                colors.surface_raised,
                colors.border_subtle,
                colors.text_disabled,
            )
        } else if self.hovered {
            (tone.hover, tone.border, tone.label)
        } else {
            (tone.fill, tone.border, tone.label)
        };
        let radius = if self.small {
            density.radius_sm
        } else {
            density.radius_md
        };
        let Joined { first, last, edge } = self.joined.unwrap_or(Joined {
            first: true,
            last: true,
            edge: true,
        });
        // A joined button is one segment of a group, so its icon sits closer to a short label.
        let icon = |icon| match self.joined {
            Some(_) => Icon::new(icon).exact_size(density.icon_sm - dp(2.)),
            None => Icon::new(icon).size(IconSize::Small),
        };
        let in_pill = self.style != ButtonStyle::Bare;
        let count = self.count.map(|count| {
            let count = div().child(count.to_string());
            count.when(in_pill, |pill| {
                pill.px(dp(5.))
                    .mr(dp(-4.))
                    .rounded(density.radius_sm)
                    .bg(tone.divider)
            })
        });
        let lead = if self.busy {
            Some(Spinner::new("busy").color(text).into_any_element())
        } else if let Some(mark) = mark {
            Some(mark.into_any_element())
        } else {
            let color = match self.icon_color {
                Some(color) if !self.disabled => color(colors),
                _ => text,
            };
            let icon = self.icon.map(|name| icon(name).color(color));
            icon.map(IntoElement::into_any_element)
        };
        let label = (!unlabeled).then_some(label);
        let id = self.id.clone();
        let face = match self.done {
            Some((words, shown)) => {
                let row = || div().flex().items_center().gap_2();
                let rest = row().children(lead).children(label);
                let check = outcome::mark(crate::Tone::Success, IconSize::Small, cx);
                let done = row().children(check).child(words);
                vec![outcome::said_over(&id, rest, done, shown, window, cx).into_any_element()]
            }
            None => lead.into_iter().chain(label).collect(),
        };
        let busy = self.busy;
        let height = if self.small { dp(24.) } else { dp(28.) };
        let button = div()
            .id(self.id)
            .debug_selector(|| match busy {
                true => format!("busy:{named}"),
                false => format!("button:{named}"),
            })
            .flex()
            .flex_none()
            .items_center()
            // A button with no label is its icon alone, with nothing to keep it apart from.
            .when(!bare, |button| {
                button.when_else(
                    self.joined.is_some(),
                    |button| button.gap_1(),
                    |button| button.gap_2(),
                )
            })
            .map(|button| match self.wraps {
                true => button.min_h(height).flex_initial().min_w_0().py(dp(3.)),
                false => button.h(height).whitespace_nowrap(),
            })
            .map(|button| match (self.wraps, self.small) {
                (true, _) => button.px_1p5(),
                (false, true) => button.px_2(),
                (false, false) => button.px_3(),
            })
            .when(first, |button| button.rounded_l(radius).border_l_1())
            .when(last, |button| {
                button
                    .rounded_r(radius)
                    .rounded_tr(nested(radius, self.corner_radius))
            })
            .border_y_1()
            .when(edge, |button| button.border_r_1())
            .bg(fill)
            .text_color(text)
            .typeset(size)
            .font_weight(FontWeight::MEDIUM)
            .children(face)
            .children(count)
            .when_some(self.tooltip, |button, (text, keys)| {
                button.with_tooltip(tooltip_with_keys(text, keys))
            })
            .when(!self.disabled && !self.busy, |button| {
                button
                    .hover(move |button| button.bg(tone.hover))
                    .when_some(self.shortcut, |button, keys| {
                        button
                            .child(div().w(HAIRLINE).h(dp(12.)).bg(tone.divider))
                            .child(
                                div()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(tone.hint)
                                    .child(keys),
                            )
                    })
                    .on_click_callback(self.on_click)
            });
        outcome::filled_outline(button, &id, Some(border), Some(fill), outcome, window, cx)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
