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

/// `path` as Windows shows it, where `app_data` is the folder `%APPDATA%` names.
#[track_caller]
fn assert_shown_on_windows(app_data: Option<&str>, path: &str, shown: &str) {
    let desktop = Desktop {
        home: Some(r"C:\Users\you".into()),
        windows: true,
        app_data: app_data.map(PathBuf::from),
        ..Desktop::default()
    };
    assert_eq!(desktop.shown(Path::new(path)), shown);
}

const ROAMING: Option<&str> = Some(r"C:\Users\you\AppData\Roaming");

#[test]
fn windows_shortens_only_what_is_in_app_data() {
    let nord = r"C:\Users\you\AppData\Roaming\Tarkka\themes\nord.toml";
    let short = r"%APPDATA%\Tarkka\themes\nord.toml";
    assert_shown_on_windows(ROAMING, nord, short);
    assert_shown_on_windows(Some(r"c:\users\you\appdata\roaming\"), nord, short);
    assert_shown_on_windows(None, nord, nord);
    assert_shown_on_windows(Some(""), nord, nord);
    let beside = r"C:\Users\you\AppData\Roaming2\nord.toml";
    assert_shown_on_windows(ROAMING, beside, beside);
}

#[test]
fn windows_shows_one_kind_of_separator() {
    let worktree = "C:/Users/you/code/tarkka-worktrees/fix-tooltip";
    let shown = r"C:\Users\you\code\tarkka-worktrees\fix-tooltip";
    assert_shown_on_windows(ROAMING, worktree, shown);
    let mixed = r"C:\Users\you\AppData\Roaming/Tarkka/themes\nord.toml";
    assert_shown_on_windows(ROAMING, mixed, r"%APPDATA%\Tarkka\themes\nord.toml");
}
