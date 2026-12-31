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
        let text = [
            ("text", colors.text),
            ("text_muted", colors.text_muted),
            ("text_faint", colors.text_faint),
            ("diff_added", colors.diff_added),
            ("diff_removed", colors.diff_removed),
            ("diff_modified", colors.diff_modified),
            ("merged", colors.merged),
            ("accent_fg", colors.accent_fg),
        ]
        .into_iter()
        .chain(
            colors
                .syntax
                .roles()
                .into_iter()
                .map(|role| (role.name, role.color)),
        );
        let surfaces = [
            ("surface_app", colors.surface_app),
            ("surface_panel", colors.surface_panel),
        ];
        for (text_name, text) in text {
            for (surface_name, surface) in surfaces {
                let ratio = contrast(text, surface);
                assert!(
                    ratio >= MINIMUM_CONTRAST,
                    "{text_name} on {surface_name} is {ratio:.2}:1 in {}",
                    built_in.name
                );
            }
        }
    }
}
