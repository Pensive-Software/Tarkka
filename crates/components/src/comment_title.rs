//! The titles in the list of comments: one over those on each file, and one that shows the
//! resolved ones.

use gpui::{App, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset};

use crate::{Callback, FadeText, FileIcon, Icon, IconName, OnClick as _, callback};

/// The title over a run of comments.
#[derive(IntoElement)]
pub struct CommentTitle {
    kind: TitleKind,
    count: usize,
}

enum TitleKind {
    File {
        icon: FileIcon,
        name: SharedString,
        folder: SharedString,
    },
    Resolved {
        open: bool,
        on_click: Option<Callback<()>>,
    },
}

impl CommentTitle {
    /// Over the comments on a file.
    pub fn file(
        icon: FileIcon,
        name: impl Into<SharedString>,
        folder: impl Into<SharedString>,
        count: usize,
    ) -> Self {
        Self {
            kind: TitleKind::File {
                icon,
                name: name.into(),
                folder: folder.into(),
            },
            count,
        }
    }

    /// Over the resolved ones, which it opens and closes.
    pub fn resolved(
        count: usize,
        open: bool,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            kind: TitleKind::Resolved {
                open,
                on_click: Some(callback(on_click)),
            },
            count,
        }
    }
}

impl RenderOnce for CommentTitle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let title = div()
            .id("comment-title")
            .flex()
            .items_center()
            .gap_2()
            .h(density.row_height)
            .px_2p5()
            .rounded(density.radius_md)
            .border_1()
            .text_color(colors.text_muted);
        let title = match self.kind {
            TitleKind::File { icon, name, folder } => title
                .border_color(colors.border)
                .bg(colors.surface_panel)
                .child(icon)
                .child(div().flex_none().text_color(colors.text_strong).child(name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(FadeText::new(folder, |colors| colors.surface_panel)),
                )
                .child(self.count.to_string()),
            TitleKind::Resolved { open, on_click } => title
                .debug_selector(|| "resolved-comments".into())
                .border_dashed()
                .border_color(colors.control_outline)
                .bg(colors.surface_panel)
                .hover(|title| title.text_color(colors.text_strong))
                .on_click_callback(on_click)
                .child(
                    Icon::new(match open {
                        true => IconName::ChevronDown,
                        false => IconName::ChevronRight,
                    })
                    .size(IconSize::Small)
                    .color(colors.text_muted),
                )
                .child(format!("{} resolved", self.count)),
        };
        div()
            .px_2()
            .pt_2()
            .pb_1p5()
            .bg(colors.surface_app)
            .typeset(density.body)
            .whitespace_nowrap()
            .child(title)
    }
}
