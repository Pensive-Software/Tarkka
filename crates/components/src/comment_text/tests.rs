use gpui::{Context, Point, TestAppContext};
use markdown::Image;
use theme::{DensityPreset, Theme};

use super::*;
use crate::Found;

/// Images that are all on their way, so each is as large as its HTML says.
struct Coming;

impl Images for Coming {
    fn find(&self, _: &Image, _: &App) -> Found {
        Found::Waiting {
            slow: false,
            size: None,
        }
    }

    fn drawn(&self, _: &Image, _: Point<Pixels>, _: &mut App) {}

    fn clicked(&self, _: &Image, _: &mut Window, _: &mut App) {}
}

/// What folding does to what someone said, going by what it was drawn as.
struct Measured {
    markdown: String,
    /// How many lines that hides.
    hidden: Option<f32>,
    /// How many pixels what shows is taller than its lines.
    images: f32,
}

impl Render for Measured {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let said = Said::new("ana", Rc::new(Document::comment(&self.markdown)));
        let said = said.images(Some(Rc::new(Coming)));
        let width = dp(400.).to_pixels(window.rem_size());
        let said = SaidInFull::new("said".into(), said, width, (dp(0.), dp(0.)));
        let text = said.text(width);
        let height = height_at(width, text, window, cx);
        self.hidden = said.hidden_lines(width, height, window, cx);
        if self.hidden.is_some() {
            let lines = SHOWN * cx.density().body.line_height.to_pixels(window.rem_size());
            let images = said.folded_height(width, window, cx) - lines;
            self.images = images.as_f32();
        }
        div()
    }
}

fn measure(markdown: &str, cx: &mut TestAppContext) -> (Option<f32>, f32) {
    cx.update(|cx| {
        cx.set_global(Theme::tarkka_dark());
        cx.set_global(DensityPreset::Calm.density());
    });
    let (view, cx) = cx.add_window_view(|_, _| Measured {
        markdown: markdown.into(),
        hidden: None,
        images: 0.,
    });
    view.read_with(cx, |view, _| (view.hidden, view.images))
}

fn lines(count: usize) -> String {
    vec!["A line."; count].join("\n")
}

const IMAGE: &str = "<img width=\"300\" height=\"400\" src=\"https://a.example/1.png\">";

#[gpui::test]
fn only_lines_of_text_count_towards_folding(cx: &mut TestAppContext) {
    let long = lines(24);
    let closed = format!("<details><summary>Before</summary>\n\n{IMAGE}\n\n</details>");
    let images = format!("{IMAGE}\n\n").repeat(12);
    for (markdown, hidden) in [
        (long.clone(), Some(12.)),
        (format!("{IMAGE}\n\n{long}"), Some(12.)),
        (format!("{IMAGE} {long}"), Some(12.)),
        // The section's title is a line too.
        (format!("{long}\n\n{closed}"), Some(13.)),
        (format!("A line.\n\n{images}"), None),
    ] {
        assert_eq!(measure(&markdown, cx).0, hidden, "{markdown}");
    }
}

#[gpui::test]
fn a_folded_comment_makes_room_for_the_images_between_its_first_lines(cx: &mut TestAppContext) {
    let (few, long) = (lines(6), lines(24));
    let list = format!("- One\n- Two\n\n  {IMAGE}\n\n{}", "- More\n".repeat(30));
    let late = format!("{}- Last\n\n  {IMAGE}", "- More\n".repeat(30));
    let closed = format!("<details><summary>Before</summary>\n\n{IMAGE}\n\n</details>");
    // Each is made 160 pixels tall, and has 8 between it and the words.
    for (markdown, images) in [
        (long.clone(), 0.),
        (format!("{IMAGE}\n\n{long}"), 168.),
        (format!("{IMAGE} {long}"), 168.),
        (format!("{few}\n\n{IMAGE}\n\n{long}"), 168.),
        (format!("{IMAGE}\n\n{few}\n\n{IMAGE}\n\n{long}"), 336.),
        (format!("{long}\n\n{IMAGE}"), 0.),
        (format!("{IMAGE}\n\n{long}\n\n{IMAGE}"), 168.),
        (list, 168.),
        (late, 0.),
        (format!("{closed}\n\n{long}"), 0.),
    ] {
        assert_eq!(measure(&markdown, cx).1, images, "{markdown}");
    }
}

#[gpui::test]
fn a_folded_comment_leaves_out_the_images_further_down_a_table(cx: &mut TestAppContext) {
    let table = |with_image: &[usize]| {
        let rows = (0..30).map(|row| match with_image.contains(&row) {
            true => format!("| {IMAGE} |\n"),
            false => "| A row |\n".to_string(),
        });
        format!("| Screen |\n|---|\n{}", rows.collect::<String>())
    };
    let (_, first) = measure(&table(&[1]), cx);
    assert!(first > 100., "{first}");
    assert_eq!(measure(&table(&[1, 28]), cx).1, first);
    assert_eq!(measure(&table(&[28]), cx).1, 0.);
}
