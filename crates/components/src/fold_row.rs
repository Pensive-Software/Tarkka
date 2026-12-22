//! A band over unchanged lines that are hidden, with buttons that show more of them from the top,
//! from the bottom or all at once.

use gpui::{App, ElementId, MouseButton, Window, div, prelude::*};
use theme::{ActiveTheme, Density, Dp, Typeset, dp};

use crate::{Button, ButtonGroup, ButtonStyle, Callback, IconName, callback, child_id};

/// The space over the band and under it.
const MARGIN: Dp = dp(2.);

#[derive(IntoElement)]
pub struct FoldRow {
    id: ElementId,
    lines: usize,
    step: usize,
    quiet: bool,
    down: Option<Callback<()>>,
    up: Option<Callback<()>>,
    all: Option<Callback<()>>,
}

impl FoldRow {
    /// A band over `lines` lines, whose buttons for part of them show `step` at a time.
    pub fn new(id: impl Into<ElementId>, lines: usize, step: usize) -> Self {
        Self {
            id: id.into(),
            lines,
            step: step.min(lines),
            quiet: false,
            down: None,
            up: None,
            all: None,
        }
    }

    /// How much height it takes with the space around it.
    pub fn height(density: &Density) -> Dp {
        density.row_height + dp(4.) + MARGIN * 2.
    }

    /// A paler band with no edges, for a page that shows many of them.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    /// Adds a button that shows lines from the top.
    pub fn on_down(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.down = Some(callback(handler));
        self
    }

    /// Adds a button that shows lines from the bottom.
    pub fn on_up(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.up = Some(callback(handler));
        self
    }

    pub fn on_all(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.all = Some(callback(handler));
        self
    }
}

impl RenderOnce for FoldRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let button = |part: &'static str, label: String, icon, handler: Option<Callback<()>>| {
            Button::new(child_id(&self.id, part), label)
                .style(ButtonStyle::Tinted)
                .icon(icon)
                .small()
                .when_some(handler, |button, handler| {
                    button.on_click(move |window, cx| handler((), window, cx))
                })
        };
        let step = self.step.to_string();
        let down = self
            .down
            .map(|down| button("down", step.clone(), IconName::ArrowDown, Some(down)));
        let up = self
            .up
            .map(|up| button("up", step, IconName::ArrowUp, Some(up)));
        let all = button("all", "All".into(), IconName::ChevronsUpDown, self.all);
        div()
            // A click on a fold is for its buttons, not for the code around it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .w_full()
            .items_center()
            .gap_1()
            .h(density.row_height + dp(4.))
            .my(MARGIN)
            .px_2()
            .bg(colors.accent_tint)
            .map(|band| match self.quiet {
                true => band.text_color(colors.text_muted),
                false => band
                    .border_y_1()
                    .border_color(colors.accent_border)
                    .text_color(colors.accent_fg),
            })
            .font_family(theme.fonts.ui.clone())
            .typeset(density.small)
            .child(ButtonGroup::new(
                [down, up, Some(all)].into_iter().flatten(),
            ))
            .child(div().pl_2().child(match self.lines {
                1 => "1 unchanged line".to_string(),
                count => format!("{count} unchanged lines"),
            }))
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use gpui::AnyElement;

    fn fold(id: &'static str, lines: usize, row: fn(FoldRow) -> FoldRow) -> AnyElement {
        div()
            .w(dp(420.))
            .child(row(FoldRow::new(id, lines, 20)))
            .into_any_element()
    }

    vec![
        mock::Mock::component("fold_row", "gallery", || {
            let both = |row: FoldRow| row.on_down(|_, _| {}).on_up(|_, _| {});
            crate::Gallery::new("FoldRow")
                .section(
                    "In one file",
                    [
                        ("Between two changes", fold("both", 64, both)),
                        (
                            "Before the first",
                            fold("up", 31, |row| row.on_up(|_, _| {})),
                        ),
                        ("Short", fold("short", 1, |row| row)),
                    ],
                )
                .section(
                    "Quiet, for many files",
                    [
                        (
                            "Between two changes",
                            fold("quiet-both", 64, |row| {
                                row.quiet().on_down(|_, _| {}).on_up(|_, _| {})
                            }),
                        ),
                        ("Short", fold("quiet-short", 12, |row| row.quiet())),
                    ],
                )
                .into_any_element()
        })
        .size(960., 380.),
    ]
}
