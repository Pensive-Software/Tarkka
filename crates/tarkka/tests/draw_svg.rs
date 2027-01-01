//! Draws SVGs with Tarkka itself as the helper, as the app does.
#![cfg(not(target_family = "wasm"))]

use std::path::Path;

use model::DrawnSvg;

fn draw(content: &str) -> Option<DrawnSvg> {
    let file =
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='500' height='500'>{content}</svg>");
    let tarkka = Path::new(env!("CARGO_BIN_EXE_tarkka"));
    svg::draw_with(tarkka, file.as_bytes(), 3000)
}

/// How many groups of their own pixels are inside each other.
fn layers(count: usize) -> String {
    let (open, close) = ("<g opacity='.9'>".repeat(count), "</g>".repeat(count));
    format!("{open}<path fill='red' d='M0 0h500v500H0z'/>{close}")
}

#[test]
fn the_helper_draws() {
    let drawn = draw("<path fill='red' d='M0 0h500v500H0z'/>").expect("it's drawn");
    assert_eq!((drawn.width, drawn.height), (500, 500));
    assert_eq!(drawn.resolution, (1000, 1000));
    assert!(
        drawn
            .pixels
            .chunks(4)
            .all(|pixel| pixel == [255, 0, 0, 255])
    );
    assert!(draw(&layers(5)).is_some());
}

#[test]
fn what_would_hang_crash_or_fill_the_memory_is_refused() {
    let circle = ["ab", "bc", "ca"].map(|ids| {
        let (id, next) = ids.split_at(1);
        format!("<mask id='{id}'><path mask='url(#{next})' d='M0 0h9v9z'/></mask>")
    });
    for (what, content) in [
        (
            "overflows the stack",
            circle.concat() + "<path mask='url(#a)' d='M0 0h9v9z'/>",
        ),
        (
            "panics twice",
            "<ellipse cx='9' cy='9' rx='8' ry='1e9'/>".into(),
        ),
        (
            "takes hours, but no memory",
            "<filter id='a'><feTurbulence numOctaves='999999999'/></filter>\
             <path filter='url(#a)' d='M0 0h9v9z'/>"
                .into(),
        ),
        ("takes 240 MB, but no time", layers(60)),
    ] {
        assert!(draw(&content).is_none(), "{what}");
    }
}
