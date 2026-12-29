//! The notices that are held, errors first, each dismissable, with Clear all at the top.

use gpui::{App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, IconSize, Shadow, Typeset, dp};

use crate::{
    Callback, CopyButton, Fix, IconButton, IconName, Tag, Tone, callback, error_text::ErrorText,
};

/// Wider than a toast, since a row has its age and dismiss button too.
const WIDTH: Dp = dp(380.);

#[derive(IntoElement)]
pub struct NoticeList {
    rows: Vec<NoticeRow>,
    on_clear: Option<Callback<()>>,
}

impl NoticeList {
    /// The rows in the order given.
    pub fn new(rows: impl IntoIterator<Item = NoticeRow>) -> Self {
        Self {
            rows: rows.into_iter().collect(),
            on_clear: None,
        }
    }

    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(callback(handler));
        self
    }
}

pub struct NoticeRow {
    id: ElementId,
    tone: Tone,
    title: SharedString,
    tag: Option<Tag>,
    count: usize,
    detail: Option<SharedString>,
    fixes: Vec<Fix>,
    age: SharedString,
    copied: Option<SharedString>,
    on_dismiss: Option<Callback<()>>,
}

impl NoticeRow {
    pub fn new(id: impl Into<ElementId>, tone: Tone, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            tone,
            title: title.into(),
            tag: None,
            count: 1,
            detail: None,
            fixes: Vec::new(),
            age: SharedString::default(),
            copied: None,
            on_dismiss: None,
        }
    }

    pub fn tag(mut self, tag: Tag) -> Self {
        self.tag = Some(tag);
        self
    }

    /// How many times it happened. Above one, it shows as `×3`.
    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Ways to fix the problem, under the detail.
    pub fn fixes(mut self, fixes: impl IntoIterator<Item = Fix>) -> Self {
        self.fixes = fixes.into_iter().collect();
        self
    }

    /// How long ago it last happened, such as `4m`.
    pub fn age(mut self, age: impl Into<SharedString>) -> Self {
        self.age = age.into();
        self
    }

    /// A button before the dismiss button that copies `text`.
    pub fn copies(mut self, text: impl Into<SharedString>) -> Self {
        self.copied = Some(text.into());
        self
    }

    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(callback(handler));
        self
    }
}

impl RenderOnce for NoticeList {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let rows = self.rows.into_iter().map(|row| {
            let group = SharedString::from(format!("notice-{:?}", row.id));
            div()
                .id(row.id)
                .group(group.clone())
                .flex()
                .gap_2p5()
                .py_2p5()
                .pl_3()
                .pr_2p5()
                .border_t_1()
                .border_color(colors.border_subtle)
                .hover(|row| row.bg(colors.surface_selected))
                .children(
                    row.tone
                        .icon(IconSize::Large, colors)
                        .map(|icon| div().mt_0p5().child(icon)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .typeset(density.body)
                                .text_color(colors.text_strong)
                                .child({
                                    let title = row.title;
                                    div()
                                        .debug_selector(|| format!("notice:{title}"))
                                        .child(title)
                                })
                                .children(row.tag)
                                .when(row.count > 1, |line| {
                                    line.child(
                                        div()
                                            .typeset(density.label)
                                            .text_color(colors.text_faint)
                                            .child(format!("×{}", row.count)),
                                    )
                                }),
                        )
                        .children(row.detail.map(|detail| {
                            div()
                                .typeset(density.small)
                                .text_color(colors.text_muted)
                                .child(ErrorText(detail))
                        }))
                        .children(row.fixes),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap_1()
                        .typeset(density.small)
                        .text_color(colors.text_faint)
                        .child(
                            div()
                                .invisible()
                                .group_hover(group, |buttons| buttons.visible())
                                .flex()
                                .gap_1()
                                .children(row.copied.map(|text| {
                                    CopyButton::new("copy", text).look(|button| {
                                        button
                                            .size(dp(20.))
                                            .on_selected()
                                            .color(|colors| colors.text_faint)
                                    })
                                }))
                                .child(
                                    IconButton::new("dismiss", IconName::X)
                                        .size(dp(20.))
                                        .on_selected()
                                        .color(|colors| colors.text_faint)
                                        .when_some(row.on_dismiss, |button, handler| {
                                            button
                                                .on_click(move |window, cx| handler((), window, cx))
                                        }),
                                ),
                        )
                        .child(row.age),
                )
        });
        div()
            .block_mouse_except_scroll()
            .flex()
            .flex_col()
            .w(WIDTH)
            .overflow_hidden()
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface_raised)
            .shadow(Shadow::Medium.layers(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(density.row_height + dp(8.))
                    .pl_3()
                    .pr_2()
                    .typeset(density.body)
                    .text_color(colors.text_strong)
                    .child(div().flex_1().child("Notices"))
                    .child(
                        div()
                            .id("clear")
                            .px_1p5()
                            .py_0p5()
                            .rounded(density.radius_sm)
                            .typeset(density.small)
                            .text_color(colors.text_muted)
                            .hover(|clear| clear.bg(colors.surface_selected))
                            .child("Clear all")
                            .when_some(self.on_clear, |clear, handler| {
                                clear.on_click(move |_, window, cx| handler((), window, cx))
                            }),
                    ),
            )
            .children(rows)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
