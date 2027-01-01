//! What stands in for the lines of a file that has none: its picture, when it is one, over how big
//! it is.

use std::sync::Arc;

use gpui::{App, RenderImage, SharedString, Window, div, img, prelude::*};
use theme::{ActiveTheme, Dp, Typeset, dp};

/// The room a picture gets. A smaller one keeps its size.
const ROOM: Dp = dp(160.);
/// How strong it shows once it's dismissed.
const DIMMED: f32 = 0.35;

#[derive(Clone)]
pub struct Picture {
    pub image: Arc<RenderImage>,
    /// Its own size, which `image` can be a smaller copy of.
    pub width: u32,
    pub height: u32,
}

/// What `FilePreview` shows of a file.
#[derive(Clone)]
pub struct Preview {
    /// None for a file that isn't a picture.
    pub picture: Option<Picture>,
    pub bytes: usize,
}

#[derive(IntoElement)]
pub struct FilePreview {
    preview: Preview,
    dimmed: bool,
}

impl FilePreview {
    pub fn new(preview: Preview) -> Self {
        Self {
            preview,
            dimmed: false,
        }
    }

    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
}

impl RenderOnce for FilePreview {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let Preview { picture, bytes } = self.preview;
        let says: SharedString = match &picture {
            Some(it) => format!("{} × {}, {}", it.width, it.height, file_size(bytes)).into(),
            None => file_size(bytes).into(),
        };
        let picture = picture.map(|it| {
            let (width, height) = (it.width as f32, it.height as f32);
            let scale = (ROOM.0 / width.max(height)).min(1.);
            let picture = img(it.image).w(dp(width * scale)).h(dp(height * scale));
            // Every picture takes the same height, so those side by side stay level.
            div().flex().items_center().h(ROOM).child(picture)
        });
        div()
            .debug_selector(|| format!("preview:{says}"))
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap_2()
            .py_4()
            .font_family(theme.fonts.ui.clone())
            .typeset(cx.density().small)
            .text_color(theme.colors.text_muted)
            .when(self.dimmed, |preview| preview.opacity(DIMMED))
            .children(picture)
            .child(says)
    }
}

/// `bytes` in the largest unit there's at least one of.
pub fn file_size(bytes: usize) -> String {
    let (kb, mb) = (1024., 1024. * 1024.);
    match bytes as f64 {
        small if small < kb => format!("{bytes} B"),
        medium if medium < mb => format!("{:.1} KB", medium / kb),
        large => format!("{:.1} MB", large / mb),
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
