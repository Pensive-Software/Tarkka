use std::rc::Rc;

use gpui::{Bounds, Context, Point, TestAppContext};
use markdown::{Document, Image};
use theme::{DensityPreset, Theme};

use super::*;
use crate::{Found, Images, MarkdownText, height_at};

/// How tall what `markdown` makes is.
struct Measured {
    markdown: &'static str,
    height: Pixels,
}

impl Render for Measured {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = dp(400.).to_pixels(window.rem_size());
        let document = Rc::new(Document::comment(self.markdown));
        let text = MarkdownText::new("table", document, width);
        self.height = height_at(width, text, window, cx);
        div()
    }
}

fn set_up(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Theme::tarkka_dark());
        cx.set_global(DensityPreset::Calm.density());
    });
}

#[gpui::test]
fn an_empty_row_is_as_tall_as_one_of_words(cx: &mut TestAppContext) {
    set_up(cx);
    let mut height = |markdown| {
        let (view, cx) = cx.add_window_view(|_, _| Measured {
            markdown,
            height: Pixels::ZERO,
        });
        view.read_with(cx, |view, _| view.height)
    };
    let words = height("| a | b |\n|---|---|\n| c | d |");
    assert_eq!(height("| a | b |\n|---|---|\n| | |"), words);
}

/// Shows images that are all still on their way, as large as their address says.
struct Shown(String);

impl Render for Shown {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let width = dp(400.).to_pixels(window.rem_size());
        let document = Rc::new(Document::comment(&self.0));
        MarkdownText::new("table", document, width).images(Some(Rc::new(Sized)))
    }
}

struct Sized;

impl Images for Sized {
    fn find(&self, image: &Image, _: &App) -> Found {
        let address = image.source.as_deref().unwrap();
        let size = address.rsplit_once('/').unwrap().1.split_once('x').unwrap();
        Found::Waiting {
            slow: false,
            size: Some((size.0.parse().unwrap(), size.1.parse().unwrap())),
        }
    }

    fn drawn(&self, _: &Image, _: Point<Pixels>, _: &mut App) {}

    fn clicked(&self, _: &Image, _: &mut Window, _: &mut App) {}
}

fn image(size: &str) -> String {
    format!("![](https://harbor.example/{size})")
}

/// Where the last image of `markdown` is at this `zoom`.
fn last_image(markdown: String, zoom: f32, cx: &mut TestAppContext) -> Bounds<Pixels> {
    let (_, cx) = cx.add_window_view(|_, _| Shown(markdown));
    cx.update(|window, _| {
        window.set_rem_size(window.rem_size() * zoom);
        window.refresh();
    });
    cx.run_until_parked();
    cx.debug_bounds("image").expect("it's drawn")
}

#[gpui::test]
fn images_stay_on_one_line_in_a_column_made_for_them(cx: &mut TestAppContext) {
    set_up(cx);
    for zoom in [0.8, 0.9, 1., 1.1, 1.25, 1.5] {
        for width in 40..60 {
            let badges = image(&format!("{width}x20")).repeat(4);
            let [one, four] = [image("40x20"), badges]
                .map(|images| last_image(format!("| |\n|---|\n| {images} |"), zoom, cx));
            assert_eq!(four.top(), one.top(), "four of {width} at {zoom}");
        }
    }
}

#[gpui::test]
fn each_line_of_images_goes_where_its_column_does(cx: &mut TestAppContext) {
    set_up(cx);
    let mut last = |align: &str, images: &str| {
        let table = format!("| |\n|{align}|\n| {} |\n| {images} |", image("400x80"));
        last_image(table, 1., cx)
    };
    let place = |align: &str, image: Bounds<Pixels>| match align {
        "---" => image.left(),
        ":-:" => image.center().x,
        _ => image.right(),
    };
    for align in ["---", ":-:", "--:"] {
        let column = last(align, "");
        for [first, then] in [
            ["300x80", "100x60"],
            ["300x80", "90x20"],
            ["320x20", "90x20"],
        ] {
            let image = last(align, &format!("{} {}", image(first), image(then)));
            assert!(image.top() > column.bottom(), "{first} is over {then}");
            assert_eq!(
                place(align, image),
                place(align, column),
                "{align} {first} {then}"
            );
        }
    }
}

#[gpui::test]
fn images_that_go_under_each_other_leave_the_next_column_as_much_as_one(cx: &mut TestAppContext) {
    set_up(cx);
    let low = "<img width=\"60\" height=\"50\" src=\"https://harbor.example/60x50\">";
    let [one, two] = [1, 2].map(|count| {
        let (images, next) = (low.repeat(count), image("900x90"));
        last_image(format!("| | |\n|---|---|\n| {images} | {next} |"), 1., cx)
    });
    assert_eq!(two.size, one.size);
}
