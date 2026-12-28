use std::sync::Arc;

use gpui::{App, RenderImage, SharedString, prelude::*};
use image::{Frame, Rgba, RgbaImage};

use super::{Avatar, Pictures};

const NAMES: [&str; 8] = [
    "leif", "ragna", "maren", "kaito", "amal", "wanda", "vera", "piotr",
];

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("avatar", "gallery", || {
            crate::Gallery::new("Avatar")
                .section(
                    "20 px",
                    NAMES.map(|name| (name, Avatar::new(name).into_any_element())),
                )
                .section(
                    "16 px",
                    NAMES.map(|name| (name, Avatar::new(name).small().into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 290.),
        mock::Mock::component("avatar", "pictures", || {
            crate::Gallery::new("Avatar")
                .section(
                    "With a picture, every other one see-through at the bottom",
                    NAMES.map(|name| (name, Avatar::new(name).into_any_element())),
                )
                .into_any_element()
        })
        .size(640., 200.)
        .with_setup(|cx| cx.set_global(Pictures(invented))),
    ]
}

fn invented(name: &SharedString, _: &mut App) -> Option<Arc<RenderImage>> {
    let at = NAMES.iter().position(|it| *it == name.as_ref())?;
    let bottom = Rgba([200, 130, 60, if at % 2 == 1 { 0 } else { 255 }]);
    let picture = RgbaImage::from_fn(80, 80, |_, y| match y {
        0..45 => Rgba([90, 180, 240, 255]),
        _ => bottom,
    });
    Some(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
}
