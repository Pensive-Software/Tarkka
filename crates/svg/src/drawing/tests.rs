use super::*;

fn file(content: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='90' height='20'>{content}</svg>")
}

fn drawn(file: &str) -> DrawnSvg {
    draw(file.as_bytes(), 3000, fonts()).expect("it's drawn")
}

#[test]
fn a_badge_is_drawn_twice_as_large_as_it_is() {
    let logo = "%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'%3E\
        %3Cpath fill='blue' d='M0 0h9v9H0z'/%3E%3C/svg%3E";
    let badge = drawn(&file(&format!(
        "<clipPath id='round'><rect width='90' height='20' rx='3'/></clipPath>
        <g clip-path='url(#round)'>
            <path fill='#555' d='M0 0h45v20H0z'/><path fill='#4c1' d='M45 0h45v20H45z'/>
        </g>
        <image x='5' y='3' width='14' height='14' href=\"data:image/svg+xml,{logo}\"/>
        <text x='20' y='14' fill='#fff' font-family='Verdana,sans-serif' font-size='11'>up</text>"
    )));
    assert_eq!((badge.width, badge.height), (90, 20));
    assert_eq!(badge.resolution, (180, 40));
    let pixel = |x: usize, y: usize| &badge.pixels[(y * 180 + x) * 4..][..4];
    assert_eq!(pixel(0, 0)[3], 0, "its corner is round");
    assert_eq!(pixel(150, 20), [0x44, 0xcc, 0x11, 255]);
    assert_eq!(pixel(24, 20), [0, 0, 255, 255], "the logo is blue");
    let mut word = (40..80).flat_map(|x| (8..32).map(move |y| (x, y)));
    assert!(word.any(|(x, y)| pixel(x, y)[0] > 200), "the word is white");
}

#[test]
fn a_fraction_of_a_pixel_isnt_squeezed_out() {
    let badge = drawn("<svg xmlns='http://www.w3.org/2000/svg' width='90.5' height='20'/>");
    assert_eq!(badge.width, 91);
    assert_eq!(badge.resolution, (182, 40));
}

#[test]
fn a_large_one_is_drawn_smaller() {
    for (width, height) in [(4000, 2000), (900_000, 500_000), (100_000, 10)] {
        let large = drawn(&format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'/>"
        ));
        assert_eq!((large.width, large.height), (width, height));
        let (columns, rows) = large.resolution;
        // Rounding each side can add a few pixels.
        assert!(columns <= 3000 && columns * rows <= 1_001_000, "{width}");
    }
}

#[test]
fn an_svg_opens_no_files() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/icons/arrow-down.svg"
    );
    assert!(std::fs::exists(path).unwrap());
    let image = drawn(&file(&format!(
        "<image width='90' height='20' href='{path}'/>"
    )));
    assert!(image.pixels.iter().all(|byte| *byte == 0));
}
