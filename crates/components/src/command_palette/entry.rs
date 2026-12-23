//! One result row: what leads it, its label with fuzzy matches, and what trails it. A row can
//! fold shut as it leaves the list, or open into it.

use std::{ops::Range, time::Duration};

use gpui::{
    Animation, AnyElement, Div, ElementId, FontWeight, HighlightStyle, SharedString, Stateful,
    StyledText, div, ease_out_quint, prelude::*,
};
use theme::{ColorRole, Density, Dp, IconSize, Theme, Typeset, dp, faded};

use super::KeyHint;
use crate::{Animate, Icon, IconName, Kbd};

/// What sits at the start of a row.
#[derive(Clone)]
pub enum Leading {
    /// A letter tile, the default project icon.
    Tile(SharedString),
    Icon(IconName),
}

/// Text on the right of a row, before the time. Gray unless a scope has a reason for color.
pub struct TrailingText {
    text: SharedString,
    color: Option<ColorRole>,
    code: bool,
    icon: Option<IconName>,
}

impl TrailingText {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            color: None,
            code: false,
            icon: None,
        }
    }

    /// An icon before the text, in the text's color, such as the arrow before a count of commits.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Picks the color role, such as `|colors| colors.diff_added`.
    pub fn color(mut self, color: ColorRole) -> Self {
        self.color = Some(color);
        self
    }

    /// In the code font, for branch names.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }
}

/// How long a leaving row takes to fold shut.
const FOLD: Duration = Duration::from_millis(220);
/// How long a leaving row's content takes to fade.
const FADE: Duration = Duration::from_millis(160);
/// How long an arriving row waits for the row it replaces to start folding.
const ARRIVE_LAG: Duration = Duration::from_millis(160);
/// How long an arriving row's highlight lasts, holding and then fading.
const HIGHLIGHT: Duration = Duration::from_millis(900);
/// How long the highlight holds before it fades.
const HIGHLIGHT_HOLD: Duration = Duration::from_millis(270);

/// A row on its way into or out of the list.
enum Motion {
    Leaving(ElementId),
    Arriving(ElementId),
}

pub struct PaletteEntry {
    leading: Option<Leading>,
    label: SharedString,
    code: bool,
    matches: Vec<Range<usize>>,
    detail: Option<SharedString>,
    code_detail: bool,
    description: Option<SharedString>,
    trailing: Vec<TrailingText>,
    when: Option<SharedString>,
    kbd: Option<SharedString>,
    control: Option<AnyElement>,
    hover_control: Option<AnyElement>,
    control_shown: bool,
    motion: Option<Motion>,
    pub(super) hints: Option<Vec<KeyHint>>,
}

impl PaletteEntry {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            leading: None,
            label: label.into(),
            code: false,
            matches: Vec::new(),
            detail: None,
            code_detail: false,
            description: None,
            trailing: Vec::new(),
            when: None,
            kbd: None,
            control: None,
            hover_control: None,
            control_shown: false,
            motion: None,
            hints: None,
        }
    }

    /// How long a row that's leaving takes to fold shut, after which its owner drops it.
    pub const LEAVES_IN: Duration = FOLD;
    /// How long a row that's arriving takes to open and lose its highlight.
    pub const ARRIVES_IN: Duration = ARRIVE_LAG.saturating_add(HIGHLIGHT);

    pub fn leading(mut self, leading: Leading) -> Self {
        self.leading = Some(leading);
        self
    }

    pub fn tile(mut self, letter: impl Into<SharedString>) -> Self {
        self.leading = Some(Leading::Tile(letter.into()));
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.leading = Some(Leading::Icon(icon));
        self
    }

    /// Draws the label in the code font, for branch and worktree names.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// Byte ranges of the label that matched the query.
    pub fn matches(mut self, matches: impl IntoIterator<Item = Range<usize>>) -> Self {
        self.matches = matches.into_iter().collect();
        self
    }

    /// Gray text after the label on the same line, such as a path or a project name.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The detail in the code font, for text out of a file, such as the line a row goes to.
    pub fn code_detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.code_detail = true;
        self.detail(detail)
    }

    /// A second line, for information worth the extra height.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn trailing(mut self, text: TrailingText) -> Self {
        self.trailing.push(text);
        self
    }

    /// Time since the last change, such as `4m`.
    pub fn when(mut self, when: impl Into<SharedString>) -> Self {
        self.when = Some(when.into());
        self
    }

    /// The command's own shortcut.
    pub fn kbd(mut self, keys: impl Into<SharedString>) -> Self {
        self.kbd = Some(keys.into());
        self
    }

    /// A control drawn at the end of the row, such as a setting's toggle.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// A control drawn before the row's trailing text, only while the pointer is over the row or
    /// the row is selected, such as a stash's Drop.
    pub fn hover_control(mut self, control: impl IntoElement) -> Self {
        self.hover_control = Some(control.into_any_element());
        self
    }

    /// Shows the hover control whether or not the pointer is over the row, such as while it asks
    /// or its work runs.
    pub fn show_control(mut self) -> Self {
        self.control_shown = true;
        self
    }

    /// Folds shut, its content fading, so the rows below slide up into its place. Its owner
    /// drops it after [`Self::LEAVES_IN`]. `id` keys the motion, so it's the same every frame.
    pub fn leaving(mut self, id: impl Into<ElementId>) -> Self {
        self.motion = Some(Motion::Leaving(id.into()));
        self
    }

    /// Opens into the list a moment after a row that leaves starts folding, with a highlight that
    /// fades, for a row that took its place elsewhere. It's done after [`Self::ARRIVES_IN`].
    pub fn arriving(mut self, id: impl Into<ElementId>) -> Self {
        self.motion = Some(Motion::Arriving(id.into()));
        self
    }

    fn height(&self, density: &Density) -> Dp {
        match self.description {
            Some(_) => density.row_height + dp(16.),
            None => density.row_height,
        }
    }

    /// Replaces the footer's default `Enter Run` while this entry is selected.
    pub fn hints(mut self, hints: impl IntoIterator<Item = KeyHint>) -> Self {
        self.hints = Some(hints.into_iter().collect());
        self
    }

    /// The row, which `on_click` makes clickable before [`moving`] puts it in motion.
    pub(super) fn render(
        mut self,
        index: usize,
        selected: bool,
        theme: &Theme,
        density: &Density,
    ) -> (Stateful<Div>, Moving) {
        let colors = &theme.colors;
        let height = self.height(density);
        let moving = Moving {
            motion: self.motion.take(),
            height,
            highlight: (!selected).then_some(colors.surface_selected),
        };
        // A row on its way out is no longer one to act on.
        let selected = selected && !matches!(moving.motion, Some(Motion::Leaving(_)));
        let highlight = HighlightStyle {
            color: Some(colors.accent_fg),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let named = self.label.clone();
        let label = StyledText::new(self.label)
            .with_highlights(self.matches.into_iter().map(|range| (range, highlight)));
        let font = |code: bool| {
            if code {
                theme.fonts.code.clone()
            } else {
                theme.fonts.ui.clone()
            }
        };

        let faint = colors.faint_text(selected);
        let group = SharedString::from(format!("palette-entry-{index}"));
        let row = div()
            .id(index)
            .debug_selector(|| group.to_string())
            .group(group.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(density.row_gap)
            .h(height)
            .px_2()
            .rounded(density.radius_md)
            .when(selected, |row| row.bg(colors.surface_selected))
            .children(self.leading.map(|leading| {
                match leading {
                    Leading::Tile(letter) => div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(dp(20.))
                        .rounded(density.radius_sm)
                        .bg(if selected {
                            colors.border
                        } else {
                            colors.surface_selected
                        })
                        .text_color(colors.text_strong)
                        .typeset(density.label)
                        .child(letter),
                    Leading::Icon(icon) => div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .w(dp(20.))
                        .child(Icon::new(icon)),
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .debug_selector(|| format!("palette-row:{named}"))
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .font_family(font(self.code))
                                    .typeset(density.body)
                                    .text_color(if selected {
                                        colors.text_strong
                                    } else {
                                        colors.text
                                    })
                                    .child(label),
                            )
                            .children(self.detail.map(|detail| {
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .font_family(font(self.code_detail))
                                    .typeset(density.small)
                                    .line_height(density.body.line_height)
                                    .text_color(faint)
                                    .child(detail)
                            })),
                    )
                    .children(self.description.map(|description| {
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .typeset(density.small)
                            .text_color(faint)
                            .child(description)
                    })),
            )
            .children(self.hover_control.map(|control| {
                div()
                    .when(!selected && !self.control_shown, |shown| {
                        shown
                            .invisible()
                            .group_hover(group, |shown| shown.visible())
                    })
                    .child(control)
            }))
            .children(self.trailing.into_iter().map(|text| {
                let color = text.color.map_or(faint, |color| color(colors));
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_0p5()
                    .whitespace_nowrap()
                    .font_family(font(text.code))
                    .typeset(density.small)
                    .text_color(color)
                    .children(
                        (text.icon).map(|icon| Icon::new(icon).size(IconSize::Small).color(color)),
                    )
                    .child(text.text)
            }))
            .children(self.when.map(|when| {
                div()
                    .flex_none()
                    .min_w(dp(24.))
                    .text_right()
                    .whitespace_nowrap()
                    .typeset(density.small)
                    .text_color(faint)
                    .child(when)
            }))
            .children(self.kbd.map(Kbd::new))
            .children(self.control);
        (row, moving)
    }
}

/// What a rendered row needs to move into or out of the list.
pub(super) struct Moving {
    motion: Option<Motion>,
    height: Dp,
    /// The fill an arriving row fades from, unless it's selected and filled as that.
    highlight: Option<gpui::Hsla>,
}

/// `row` folding shut or opening, as its entry asked, or else still.
pub(super) fn moving(row: Stateful<Div>, moving: Moving) -> AnyElement {
    let Moving {
        motion,
        height,
        highlight,
    } = moving;
    let ease = ease_out_quint();
    // How far `elapsed` is through the part of a motion that starts at `since` and lasts `over`.
    let part = move |elapsed: Duration, since: Duration, over: Duration| {
        let into = elapsed.saturating_sub(since).as_secs_f32() / over.as_secs_f32();
        ease(into.min(1.))
    };
    match motion {
        None => row.into_any_element(),
        Some(Motion::Leaving(id)) => row
            .overflow_hidden()
            .animate(id, Animation::new(FOLD), move |row, delta| {
                let elapsed = FOLD.mul_f32(delta);
                let folded = part(elapsed, Duration::ZERO, FOLD);
                let faded = part(elapsed, Duration::ZERO, FADE);
                row.h(height * (1. - folded)).opacity(1. - faded)
            })
            .into_any_element(),
        Some(Motion::Arriving(id)) => {
            let total = PaletteEntry::ARRIVES_IN;
            row.overflow_hidden()
                .animate(id, Animation::new(total), move |row, delta| {
                    let elapsed = total.mul_f32(delta);
                    let opened = part(elapsed, ARRIVE_LAG, FOLD);
                    let shown = part(elapsed, ARRIVE_LAG, FADE);
                    let hold = ARRIVE_LAG + HIGHLIGHT_HOLD;
                    let cleared = part(elapsed, hold, HIGHLIGHT - HIGHLIGHT_HOLD);
                    let row = row.opacity(shown);
                    let row = match highlight {
                        Some(fill) => row.bg(faded(fill, 1. - cleared)),
                        None => row,
                    };
                    // Let go of the height once it's reached, so the row keeps its own.
                    match opened < 1. {
                        true => row.h(height * opened),
                        false => row,
                    }
                })
                .into_any_element()
        }
    }
}
