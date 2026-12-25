use super::*;

#[test]
fn terminal_colors_past_the_roles_follow_xterm() {
    let colors = crate::BUILT_IN[0].theme().colors;
    assert_eq!(colors.ansi(9), colors.ansi_bright_red);
    assert_eq!(colors.ansi(16), program_color(0, 0, 0));
    assert_eq!(colors.ansi(196), program_color(255, 0, 0));
    assert_eq!(colors.ansi(110), program_color(135, 175, 215));
    assert_eq!(colors.ansi(232), program_color(8, 8, 8));
    assert_eq!(colors.ansi(255), program_color(238, 238, 238));
}

#[test]
fn text_meets_the_contrast_minimum_on_every_surface_it_sits_on() {
    for built_in in &crate::BUILT_IN {
        let colors = built_in.theme().colors;
        let text = colors.text_roles().into_iter().chain(colors.syntax.roles());
        let low = colors.low_contrast(text.collect()).into_iter();
        let low: Vec<_> = low.map(|(role, contrast)| (role.name, contrast)).collect();
        assert!(low.is_empty(), "{low:?} in {}", built_in.name);
    }
}

#[test]
fn a_see_through_color_is_measured_over_the_surface() {
    let mut colors = crate::BUILT_IN[0].theme().colors;
    colors.text = faded(colors.text, 0.1);
    let low = colors.low_contrast(colors.text_roles());
    assert_eq!(low.len(), 1);
    assert_eq!(low[0].0.name, "text");
}
