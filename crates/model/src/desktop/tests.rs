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

#[test]
fn an_error_names_the_home_folder_with_a_tilde() {
    let desktop = Desktop {
        home: Some("/home/you".into()),
        ..Desktop::default()
    };
    for (error, shown) in [
        (
            "`git switch` failed in /home/you/code/app: Unable to create \
             '/home/you/code/app/.git/index.lock': File exists.",
            "`git switch` failed in ~/code/app: Unable to create \
             '~/code/app/.git/index.lock': File exists.",
        ),
        ("/home/you: not a repository", "~: not a repository"),
        (
            "/home/your/code and /home/you.old",
            "/home/your/code and /home/you.old",
        ),
        ("/mnt/home/you/code", "/mnt/home/you/code"),
        ("file:///home/you/code", "file:///home/you/code"),
    ] {
        assert_eq!(desktop.shown_in(error), shown);
    }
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

#[test]
fn a_clock_reads_the_time_where_the_computer_is() {
    let time_zone = TimeZone::fixed(jiff::tz::offset(-5));
    let desktop = Desktop {
        time_zone,
        ..Desktop::default()
    };
    let half_past_three = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(12_600);
    assert_eq!(desktop.clock(half_past_three), "22:30");
}

#[gpui::test]
fn file_explorer_is_given_a_path_with_no_slash(cx: &mut gpui::TestAppContext) {
    struct Shown(std::cell::RefCell<PathBuf>);
    impl Global for Shown {}

    let desktop = Desktop {
        windows: true,
        file_manager: Some(FileManager::new("File Explorer", |path, cx| {
            cx.global::<Shown>().0.replace(path.into());
        })),
        ..Desktop::default()
    };
    cx.update(|cx| {
        cx.set_global(Shown(Default::default()));
        let file = Path::new("//wsl.localhost/Ubuntu/code/tarkka").join("src/main.rs");
        desktop.open_in_file_manager(&file, cx);
        let shown = cx.global::<Shown>().0.take();
        assert_eq!(
            shown,
            Path::new(r"\\wsl.localhost\Ubuntu\code\tarkka\src\main.rs")
        );
    });
}
