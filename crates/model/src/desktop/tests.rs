use super::*;

#[test]
fn a_path_in_the_home_folder_starts_with_a_tilde() {
    let desktop = Desktop {
        home: Some("/home/you".into()),
        ..Desktop::default()
    };
    assert_eq!(
        desktop.shown(Path::new("/home/you/.config/tarkka/themes/nord.toml")),
        "~/.config/tarkka/themes/nord.toml"
    );
    assert_eq!(desktop.shown(Path::new("/etc/nord.toml")), "/etc/nord.toml");
}
