use std::{rc::Rc, sync::Arc};

use gpui::{AnyElement, App, Pixels, Point, RenderImage, Window, div, prelude::*};
use image::{Frame, Rgba, RgbaImage};
use markdown::{Document, Image};
use theme::{ActiveTheme, DensityPreset, Theme, dp};

use super::{Found, Images};
use crate::{MarkdownText, Picture};

pub(crate) const LONG: &str = "The screen on the north pier after the 06:55 from Alder was three minutes late, \
    with the boat it holds, how long that is for and the time it leaves at, in the words the harbor \
    office asked for and as large as people on the train can read through a wet window";

/// Every image, in the state its address names.
pub(crate) struct Invented;

impl Images for Invented {
    fn find(&self, image: &Image, _: &App) -> Found {
        let source = image.source.as_deref().unwrap_or_default();
        let (_, state) = source.rsplit_once('/').unwrap_or_default();
        let waiting = |slow| Found::Waiting { slow, size: None };
        match state {
            "new" => waiting(false),
            "slow" => waiting(true),
            "broken" => Found::Failed,
            size => {
                let (width, height) = size.split_once('x').expect("a size");
                loaded(width.parse().unwrap(), height.parse().unwrap())
            }
        }
    }

    fn drawn(&self, _: &Image, _: Point<Pixels>, _: &mut App) {}

    fn clicked(&self, _: &Image, _: &mut Window, _: &mut App) {}
}

/// A screen that says when boats leave, in its corners too so none of them can go missing.
pub(crate) fn loaded(width: u32, height: u32) -> Found {
    let unit = (width.min(height) / 12).max(2);
    let picture = RgbaImage::from_fn(width, height, |x, y| {
        if height <= 32 {
            return badge_pixel(x, y, width, height);
        }
        let (column, row) = (x / unit, y / unit);
        let inside = (1..width / unit - 1).contains(&column);
        let words = row % 2 == 1 && inside && (column + row) % 7 != 0;
        // BGRA, as GPUI draws it.
        match words {
            true => Rgba([120, 190, 240, 255]),
            false => Rgba([70, 48, 34, 255]),
        }
    });
    Found::Loaded {
        picture: Picture {
            image: Arc::new(RenderImage::new(vec![Frame::new(picture)])),
            width,
            height,
        },
        spun_until: None,
    }
}

/// Of a word on gray beside one on green.
fn badge_pixel(x: u32, y: u32, width: u32, height: u32) -> Rgba<u8> {
    let half = width / 2;
    let in_words = (height / 3..height - height / 3).contains(&y);
    let in_word = (5..half - 4).contains(&(x % half));
    match (in_words && in_word && !x.is_multiple_of(7), x < half) {
        (true, _) => Rgba([240, 240, 240, 255]),
        (_, true) => Rgba([90, 85, 85, 255]),
        (_, false) => Rgba([74, 150, 60, 255]),
    }
}

#[derive(IntoElement)]
struct Sample {
    markdown: String,
    width: f32,
}

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = dp(self.width);
        let document = Rc::new(Document::comment(&self.markdown));
        let text = MarkdownText::new("sample", document, width.to_pixels(window.rem_size()));
        div()
            .w(width)
            .text_color(cx.theme().colors.text)
            .child(text.images(Some(Rc::new(Invented))))
    }
}

fn sample(label: &'static str, width: f32, markdown: String) -> (&'static str, AnyElement) {
    let sample = Sample { markdown, width };
    let sample = div().id(label).child(sample);
    (label, sample.into_any_element())
}

/// An image in `state` that's given a size.
fn sized(alt: &str, (width, height): (u32, u32), state: &str) -> String {
    let source = format!("https://harbor.example/{state}");
    format!("<img alt=\"{alt}\" width=\"{width}\" height=\"{height}\" src=\"{source}\">")
}

fn unsized_in(alt: &str, state: &str) -> String {
    format!("![{alt}](https://harbor.example/{state})")
}

fn loading() -> AnyElement {
    crate::Gallery::new("MarkdownText")
        .section(
            "The size is known, and the wait just started",
            [
                sample("A name", 340., sized("The north pier", (1440, 900), "new")),
                sample("No name", 340., sized("", (1440, 900), "new")),
                sample("A long one", 340., sized(LONG, (1440, 900), "new")),
            ],
        )
        .section(
            "It takes long enough for a spinner",
            [
                sample("A name", 340., sized("The north pier", (1440, 900), "slow")),
                sample("No name", 340., sized("", (1440, 900), "slow")),
                sample("A long one", 340., sized(LONG, (1440, 900), "slow")),
            ],
        )
        .section(
            "Too long for its box",
            [
                sample("Low", 340., sized(LONG, (340, 110), "slow")),
                sample("Narrow", 340., sized(LONG, (170, 200), "slow")),
                sample("One line", 340., sized(LONG, (340, 60), "slow")),
            ],
        )
        .section(
            "Small boxes",
            [
                sample("A line", 150., sized("Coverage", (120, 30), "slow")),
                sample(
                    "Without a spinner",
                    150.,
                    sized("Coverage", (120, 30), "new"),
                ),
                sample("An icon", 150., sized("Coverage", (64, 64), "new")),
                sample("A spinner", 150., sized("Coverage", (64, 64), "slow")),
                sample("A badge", 150., sized("Coverage", (90, 20), "slow")),
            ],
        )
        .section(
            "The size isn't known",
            [
                sample("A name", 250., unsized_in("The north pier", "new")),
                sample("No name", 250., unsized_in("", "new")),
                sample("A long one", 250., unsized_in(LONG, "new")),
                sample("Slow", 250., unsized_in(LONG, "slow")),
            ],
        )
        .section(
            "It can't be shown",
            [
                sample(
                    "A name",
                    250.,
                    sized("The north pier", (1440, 900), "broken"),
                ),
                sample("No name", 250., sized("", (1440, 900), "broken")),
                sample("A long one", 250., unsized_in(LONG, "broken")),
            ],
        )
        .into_any_element()
}

/// A table of one row of `cells` under as many titles.
fn table(cells: &[String]) -> String {
    let titles = ["Before", "After", "On a phone", "At night"];
    let titles = titles[..cells.len()].join(" | ");
    let line = "---|".repeat(cells.len());
    format!("| {titles} |\n|{line}\n| {} |", cells.join(" | "))
}

fn in_tables() -> AnyElement {
    let wide = || unsized_in("The north pier", "1440x900");
    crate::Gallery::new("MarkdownText")
        .section(
            "Side by side",
            [
                sample("Two", 520., table(&[wide(), wide()])),
                sample(
                    "Smaller than their columns",
                    520.,
                    table(&[unsized_in("", "120x80"), unsized_in("", "60x140")]),
                ),
            ],
        )
        .section(
            "Too many to fit",
            [
                sample("Three", 520., table(&[wide(), wide(), wide()])),
                sample("In a narrow card", 300., table(&[wide(), wide()])),
            ],
        )
        .section(
            "With words",
            [
                sample(
                    "Around one",
                    520.,
                    table(&[format!("It said nothing {} so people left", wide()), wide()]),
                ),
                sample(
                    "In the middle and at the end",
                    520.,
                    format!(
                        "| Screen | How it looks |\n|:-:|--:|\n| {} | The screen on the north pier says why \
                         the boat waits, and for how long |",
                        unsized_in("", "160x100")
                    ),
                ),
            ],
        )
        .section(
            "Not all there",
            [
                sample(
                    "The size is known",
                    520.,
                    table(&[sized("The north pier", (1440, 900), "slow"), wide()]),
                ),
                sample(
                    "The size isn't known",
                    520.,
                    table(&[unsized_in("The north pier", "slow"), unsized_in(LONG, "slow")]),
                ),
                sample(
                    "It can't be shown",
                    520.,
                    table(&[unsized_in("The north pier", "broken"), unsized_in("", "broken")]),
                ),
                sample(
                    "One of a long name can't",
                    520.,
                    table(&[unsized_in(LONG, "broken"), wide()]),
                ),
                sample("One over a column can't be shown", 520., {
                    let broken = unsized_in("The north pier", "broken");
                    format!("| {broken} | |\n|---|---|\n| | |\n| Waiting | |")
                }),
            ],
        )
        .into_any_element()
}

fn badges() -> AnyElement {
    let badge = |width| unsized_in("Coverage", &format!("{width}x20"));
    let several = |count| -> String { (0..count).map(|_| badge(90) + " ").collect() };
    let wide = || unsized_in("The north pier", "1440x900");
    let title = "**Keep the hold of a boat that's late**";
    crate::Gallery::new("MarkdownText")
        .section(
            "In a row",
            [
                sample("A title after one", 340., format!("{} {title}", badge(38))),
                sample("Several", 340., several(3)),
                sample("More than fit", 340., several(5)),
                sample(
                    "With a lot of words",
                    340.,
                    format!("{} {LONG}", badge(60)),
                ),
                sample(
                    "No room for the words",
                    200.,
                    format!("{} {title}", badge(120)),
                ),
                sample("Of other heights", 340., {
                    let (low, high) = (unsized_in("", "60x12"), unsized_in("", "60x32"));
                    format!("{low} {} {high} {LONG}", badge(60))
                }),
            ],
        )
        .section(
            "With others",
            [
                sample("In a sentence", 340., {
                    format!("It says {} on the pier, and {} too", badge(38), badge(60))
                }),
                sample("A line each", 340., {
                    format!("{} First\n{} Then\nAnd last", badge(38), badge(60))
                }),
                sample("A large one between", 340., {
                    format!("{} {} {} {title}", badge(38), wide(), badge(38))
                }),
                sample(
                    "Words after a large one",
                    340.,
                    format!("{} {title}", wide()),
                ),
                sample(
                    "In a list",
                    340.,
                    format!("- {} First\n- {} Then", badge(38), badge(60)),
                ),
            ],
        )
        .section(
            "Not all there",
            [
                sample("Loading", 340., {
                    let slow = unsized_in("Coverage", "slow");
                    format!("{slow} {slow} {title}")
                }),
                sample("Its size is known", 340., {
                    format!("{} {title}", sized("Coverage", (90, 20), "slow"))
                }),
                sample("They can't be shown", 340., {
                    let broken = unsized_in("Coverage", "broken");
                    format!("{broken} {} {title}", unsized_in(LONG, "broken"))
                }),
            ],
        )
        .section(
            "In a table",
            [
                sample(
                    "Small ones",
                    520.,
                    table(&[several(2), badge(38) + " " + title]),
                ),
                sample("Beside a long text", 760., {
                    let row = |width, text| format!("| {} | {text} |\n", badge(width));
                    format!(
                        "| Check | What it found |\n|---|---|\n{}{}",
                        row(60, "Every boat that waited for a late train left within ten minutes of its time"),
                        row(90, "Two screens on the north pier still said the old time after the boat had left")
                    )
                }),
                sample("In four columns", 760., {
                    let row = |name, text| {
                        format!("| `{name}` | {} | {text} | 2 min ago |\n", badge(60))
                    };
                    format!(
                        "| Part | Result | What it found | Updated |\n|---|---|---|---|\n{}{}",
                        row("holds", "Every boat that waited for a late train left within ten minutes"),
                        row("screens", "Two screens on the north pier still said the old time")
                    )
                }),
                sample("In the middle and at the end", 520., {
                    let large = |size| unsized_in("The north pier", size);
                    format!(
                        "| Checks | How it went |\n|:-:|--:|\n| {} | {} {} |\n| {} | {} |\n| {} Before | {} {} |",
                        several(3),
                        badge(38),
                        "It's three minutes late, so the boat waits for it",
                        several(1),
                        several(3),
                        large("200x80"),
                        large("200x80"),
                        large("120x60"),
                    )
                }),
            ],
        )
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("markdown_text", "images", || {
            let between =
                |image: String| format!("It said this before:\n\n{image}\n\nNow it waits.");
            crate::Gallery::new("MarkdownText")
                .section(
                    "As large as they are",
                    [
                        sample(
                            "Smaller than the text",
                            340.,
                            between(unsized_in("", "260x120")),
                        ),
                        sample("Wider", 340., between(unsized_in("", "1440x700"))),
                        sample(
                            "Given a size",
                            340.,
                            between(sized("", (200, 100), "1440x720")),
                        ),
                    ],
                )
                .section(
                    "No taller than 480 px",
                    [
                        sample("A phone", 340., between(unsized_in("", "600x1300"))),
                        sample(
                            "In a list and a quote",
                            340.,
                            format!(
                                "- First\n\n  {}\n\n> Then\n> {}",
                                unsized_in("", "900x300"),
                                unsized_in("", "900x300")
                            ),
                        ),
                        sample("In a link", 340., {
                            format!("[{}](https://harbor.example)", unsized_in("", "800x500"))
                        }),
                    ],
                )
                .into_any_element()
        })
        .size(1120., 1090.),
        mock::Mock::component("markdown_text", "badges", badges).size(1120., 2175.),
        mock::Mock::component("markdown_text", "images_in_tables", in_tables).size(1120., 1620.),
        mock::Mock::component("markdown_text", "images_loading", loading).size(1120., 1400.),
        mock::Mock::component("markdown_text", "images_loading_light_dense", loading)
            .size(1120., 1360.)
            .with_setup(|cx| {
                cx.set_global(Theme::tarkka_light());
                cx.set_global(DensityPreset::Dense.density());
            }),
    ]
}
