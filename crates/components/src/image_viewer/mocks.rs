use gpui::{AnyElement, App, Window, div, prelude::*, size};
use theme::dp;

use super::{ImageViewer, Thumbnail, ViewerKeys};
use crate::{
    Found, Gallery,
    markdown_text::image_mocks::{LONG, loaded},
};

const ABOUT: &str = "In the description · 1440 × 900, 251.4 KB, PNG";

fn thumbnail(found: &Found) -> Thumbnail {
    match found {
        Found::Loaded { picture, .. } => Some(picture.image.clone()),
        _ => None,
    }
}

/// The viewer in a window `window` large, on the image `at` its place among `count`.
#[derive(IntoElement)]
struct Sample {
    window: (f32, f32),
    found: Found,
    name: &'static str,
    about: &'static str,
    at: usize,
    count: usize,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            window: (960., 620.),
            found: loaded(1440, 900),
            name: "The screen on the north pier",
            about: ABOUT,
            at: 1,
            count: 4,
        }
    }
}

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let (width, height) = self.window;
        let room = size(dp(width), dp(height)).map(|side| side.to_pixels(window.rem_size()));
        let others = [(600, 1300), (1440, 900), (900, 300), (120, 80)];
        let images: Vec<_> = (0..self.count)
            .map(|at| match at == self.at {
                true => thumbnail(&self.found),
                // The last one is still on its way.
                false if at + 1 == self.count => None,
                false => {
                    let (width, height) = others[at % others.len()];
                    thumbnail(&loaded(width, height))
                }
            })
            .collect();
        let keys = ViewerKeys {
            close: Some("Esc".into()),
            ..ViewerKeys::default()
        };
        ImageViewer::new("viewer", images, self.at, self.found, room)
            .name(self.name)
            .about(self.about)
            .keys(keys)
            .on_go(std::rc::Rc::new(|_, _, _| {}))
            .on_open(|_, _| {})
            .on_close(|_, _| {})
    }
}

fn sample(label: &'static str, sample: Sample) -> (&'static str, AnyElement) {
    (label, div().id(label).child(sample).into_any_element())
}

fn states() -> AnyElement {
    let waiting = |slow| Found::Waiting { slow, size: None };
    let place = "From ragna, 3h ago";
    Gallery::new("ImageViewer")
        .section(
            "One of several",
            [
                sample(
                    "First",
                    Sample {
                        at: 0,
                        ..Sample::default()
                    },
                ),
                sample(
                    "Last",
                    Sample {
                        at: 3,
                        ..Sample::default()
                    },
                ),
            ],
        )
        .section(
            "On its way, or not",
            [
                sample(
                    "For a while",
                    Sample {
                        found: waiting(true),
                        about: place,
                        ..Sample::default()
                    },
                ),
                sample(
                    "It can't be shown",
                    Sample {
                        found: Found::Failed,
                        about: place,
                        ..Sample::default()
                    },
                ),
            ],
        )
        .section(
            "Names",
            [
                sample(
                    "None, and the only image",
                    Sample {
                        name: "Image",
                        at: 0,
                        count: 1,
                        ..Sample::default()
                    },
                ),
                sample(
                    "A long one",
                    Sample {
                        name: LONG,
                        ..Sample::default()
                    },
                ),
            ],
        )
        .section(
            "Sizes",
            [
                sample(
                    "Tiny",
                    Sample {
                        found: loaded(40, 40),
                        ..Sample::default()
                    },
                ),
                sample(
                    "Tall",
                    Sample {
                        found: loaded(300, 3000),
                        ..Sample::default()
                    },
                ),
                sample(
                    "Wide",
                    Sample {
                        found: loaded(3000, 60),
                        ..Sample::default()
                    },
                ),
                sample(
                    "More than fit under it",
                    Sample {
                        at: 0,
                        count: 14,
                        ..Sample::default()
                    },
                ),
            ],
        )
        .section(
            "Small windows",
            [
                sample(
                    "Narrow",
                    Sample {
                        window: (420., 560.),
                        name: LONG,
                        ..Sample::default()
                    },
                ),
                sample(
                    "Low",
                    Sample {
                        window: (960., 360.),
                        ..Sample::default()
                    },
                ),
                sample(
                    "Both",
                    Sample {
                        window: (360., 240.),
                        found: Found::Failed,
                        ..Sample::default()
                    },
                ),
            ],
        )
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![mock::Mock::component("image_viewer", "gallery", states).size(1800., 3780.)]
}
