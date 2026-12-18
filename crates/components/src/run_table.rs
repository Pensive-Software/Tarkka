//! A table of run configurations by name and command, edited in place: a row opens into fields
//! that line up with its columns, and a new one is typed into the empty last row.

use gpui::{AnyElement, App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use crate::{Callback, Card, Icon, IconName};

/// How wide the Name column is. A field in it is as wide, less the row's inset.
const NAME_WIDTH: f32 = 120.;

/// A field of a row being edited.
pub struct RunField {
    pub input: AnyElement,
    pub focused: bool,
    /// Whether what it holds was refused, such as a name already taken.
    pub refused: bool,
}

pub enum RunRow {
    Saved {
        name: SharedString,
        command: SharedString,
    },
    /// A row being edited or added, with what goes under its fields.
    Open {
        name: RunField,
        command: RunField,
        below: AnyElement,
    },
    /// The empty last row a new configuration is typed into.
    Draft,
}

#[derive(IntoElement)]
pub struct RunTable {
    id: ElementId,
    rows: Vec<RunRow>,
    editable: bool,
    hovered: Option<usize>,
    on_click: Option<Callback<usize>>,
}

impl RunTable {
    pub fn new(id: impl Into<ElementId>, rows: Vec<RunRow>) -> Self {
        Self {
            id: id.into(),
            rows,
            editable: false,
            hovered: None,
            on_click: None,
        }
    }

    /// Shows a pencil on a saved row under the pointer, and lets a click on a saved row or the
    /// draft open it.
    pub fn editable(mut self, editable: bool) -> Self {
        self.editable = editable;
        self
    }

    /// Draws a row as hovered, for a mock. The pointer does the same.
    pub fn hovered(mut self, hovered: Option<usize>) -> Self {
        self.hovered = hovered;
        self
    }

    /// Called with the index of the saved row or the draft that was clicked.
    pub fn on_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }
}

impl RenderOnce for RunTable {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let code = cx.theme().fonts.code.clone();
        let line = || div().flex().items_center().gap_3().pl_3p5().pr_2p5();
        let header = line()
            .h(density.row_height)
            .typeset(density.small)
            .text_color(colors.text_faint)
            .child(div().flex_none().w(dp(NAME_WIDTH)).child("Name"))
            .child(div().flex_1().child("Command"));
        let field = |field: RunField, code_font: bool| {
            div()
                .flex()
                .items_center()
                .h(dp(28.))
                .px_2()
                .overflow_hidden()
                .rounded(density.radius_md)
                .border_1()
                .border_color(if field.refused {
                    crate::Tone::Error.outline(colors)
                } else if field.focused {
                    colors.border_focus
                } else {
                    colors.control_outline
                })
                .bg(colors.surface_app)
                .text_color(colors.text_strong)
                .when(code_font, |field| {
                    field.font_family(code.clone()).typeset(density.small)
                })
                .child(field.input)
        };
        let rows = self.rows.into_iter().enumerate().map(|(index, row)| {
            let group: SharedString = format!("run-row-{index}").into();
            let hovered = self.hovered == Some(index);
            let clicks = self.editable && !matches!(row, RunRow::Open { .. });
            let row = match row {
                RunRow::Saved { name, command } => line()
                    .min_h(dp(40.))
                    .child(div().flex_none().w(dp(NAME_WIDTH)).truncate().child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(code.clone())
                            .typeset(density.small)
                            .text_color(colors.text_muted)
                            .child(command),
                    )
                    .child(div().flex_none().w(dp(20.)).flex().justify_end().when(
                        self.editable,
                        |slot| {
                            slot.child(
                                Icon::new(IconName::Pencil)
                                    .size(IconSize::Small)
                                    .color(colors.text_faint),
                            )
                            .when(!hovered, |slot| {
                                slot.opacity(0.)
                                    .group_hover(group.clone(), |slot| slot.opacity(1.))
                            })
                        },
                    )),
                RunRow::Draft => line()
                    .min_h(dp(40.))
                    .text_color(colors.text_disabled)
                    .child(div().flex_none().w(dp(NAME_WIDTH)).child("Name"))
                    .child(
                        div()
                            .flex_1()
                            .font_family(code.clone())
                            .typeset(density.small)
                            .child("Command to run"),
                    ),
                RunRow::Open {
                    name,
                    command,
                    below,
                } => div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_1p5()
                    .pb_2p5()
                    .pl_2()
                    .pr_2p5()
                    .bg(colors.surface_raised)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_none()
                                    .w(dp(NAME_WIDTH + 6.))
                                    .child(field(name, false)),
                            )
                            .child(div().flex_1().min_w_0().child(field(command, true))),
                    )
                    .child(
                        div()
                            .pl_1p5()
                            .typeset(density.small)
                            .text_color(colors.text_faint)
                            .child(below),
                    ),
            };
            let on_click = self.on_click.clone().filter(|_| clicks);
            div()
                .id(index)
                .group(group)
                .child(row)
                .when_some(on_click, |row, on_click| {
                    row.cursor_pointer()
                        .on_click(move |_, window, cx| on_click(index, window, cx))
                })
        });
        Card::new(self.id)
            .header(header)
            .rows(rows)
            .hovered(self.hovered)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::{Button, ButtonStyle, Kbd};

    fn saved(name: &'static str, command: &'static str) -> RunRow {
        RunRow::Saved {
            name: name.into(),
            command: command.into(),
        }
    }

    fn project() -> Vec<RunRow> {
        vec![
            saved("tarkka", "cargo run"),
            saved(
                "demo",
                "cargo run -p tarkka --features demo -- --size 1280x800",
            ),
            saved("mocks", "cargo mocks"),
        ]
    }

    fn open(name: &'static str, command: &'static str, below: AnyElement) -> RunRow {
        let field = |text: &'static str, focused| RunField {
            input: div().child(text).into_any_element(),
            focused,
            refused: false,
        };
        RunRow::Open {
            name: field(name, false),
            command: field(command, true),
            below,
        }
    }

    fn table(table: RunTable) -> AnyElement {
        div().w(dp(620.)).child(table).into_any_element()
    }

    vec![
        mock::Mock::component("run_table", "gallery", || {
            let editing = || {
                let buttons = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1())
                    .child(
                        Button::new("delete", "Delete")
                            .style(ButtonStyle::Secondary)
                            .small(),
                    )
                    .child(
                        Button::new("cancel", "Cancel")
                            .style(ButtonStyle::Secondary)
                            .small(),
                    )
                    .child(
                        Button::new("save", "Save")
                            .style(ButtonStyle::Primary)
                            .small(),
                    );
                let mut rows = project();
                rows[1] = open(
                    "demo",
                    "cargo run -p tarkka --features demo -- --size 1280x800",
                    buttons.into_any_element(),
                );
                rows.push(RunRow::Draft);
                rows
            };
            let adding = || {
                let hint = div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(Kbd::new("Enter"))
                    .child("adds it")
                    .child(div().w(dp(8.)))
                    .child(Kbd::new("Esc"))
                    .child("clears it");
                let mut rows = vec![saved("docs", "mdbook serve docs")];
                rows.push(open(
                    "trace",
                    "RUST_LOG=debug cargo run",
                    hint.into_any_element(),
                ));
                rows
            };
            let mut reading = project();
            reading.push(RunRow::Draft);
            crate::Gallery::new("RunTable")
                .section(
                    "Editable",
                    [
                        (
                            "With demo hovered",
                            table(
                                RunTable::new("reading", reading)
                                    .editable(true)
                                    .hovered(Some(1)),
                            ),
                        ),
                        (
                            "Editing demo",
                            table(RunTable::new("editing", editing()).editable(true)),
                        ),
                        (
                            "Adding one",
                            table(RunTable::new("adding", adding()).editable(true)),
                        ),
                    ],
                )
                .section(
                    "Read-only",
                    [("", table(RunTable::new("read-only", project())))],
                )
                .into_any_element()
        })
        .size(800., 1180.),
    ]
}
