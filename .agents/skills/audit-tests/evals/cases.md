# Tests to audit

These are the tests a branch adds or changes. Each one names the file it lives in.

## C01: `the_worktree_menus_trash_deletes_a_merged_worktree`

In `crates/ui/tests/flows/menus.rs`.

```rust
#[gpui::test]
fn the_worktree_menus_trash_deletes_a_merged_worktree(cx: &mut TestAppContext) {
    let (app, mut window) = harbor(cx);
    window.click("worktrees");
    // fix/tooltip-clip, the third row, is merged and has nothing uncommitted.
    window.press(Key::Down);
    window.press(Key::Down);
    window.press(Key::DeleteRow);
    let repository = app.project_repository(HARBOR);
    let merged = Path::new("~/code/harbor-wt/tooltip-clip");
    assert!(
        !repository.worktrees.iter().any(|it| it.path == merged),
        "the worktree is still there"
    );
    assert!(window.shows("menu:Worktrees"));
}
```

## C02: `a_missing_git_says_where_to_get_it_on_linux`

In `crates/model/src/git_problem.rs`.

```rust
#[test]
fn a_missing_git_says_where_to_get_it_on_linux() {
    let notice = GitProblem::Missing.notice(Platform::Linux);
    assert_eq!(notice.title, "Couldn't find Git");
    assert_eq!(
        notice.detail.as_deref(),
        Some(
            "Tarkka needs Git 2.36 or newer. Install it with your package manager, such as \
             `sudo apt install git`. See https://git-scm.com/install/linux for other systems."
        )
    );
}
```

## C03: `a_run_that_fails_shows_on_the_run_button`

In `crates/ui/tests/flows/runs.rs`.

```rust
#[gpui::test]
fn a_run_that_fails_shows_on_the_run_button(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    pick(&mut window, FAILING);
    window.click("run");
    assert!(window.shows("run-failed"));
    assert!(!window.shows("notice-tooltip:Running needs the desktop app"));
}
```

## C04: `a_newer_major_release_is_newer_whatever_its_minor`

In `crates/model/src/git_problem.rs`.

```rust
#[test]
fn a_newer_major_release_is_newer_whatever_its_minor() {
    assert!(GitVersion::new(3, 0, 0) > GitVersion::new(2, 36, 0));
    assert!(GitVersion::new(3, 0, 0) > GitVersion::new(2, 99, 9));
}
```

## C05: `leaving_a_window_saves_as_its_own_project_says`

In `crates/ui/tests/flows/windows.rs`.

```rust
#[gpui::test]
fn leaving_a_window_saves_as_its_own_project_says(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    app.project_settings(TARKKA, "editor.save = \"manual\"\n");
    let mut tarkka = app.open(TARKKA);
    let mut harbor = app.open(HARBOR);
    type_then_leave(&mut tarkka, &mut harbor);
    assert!(!app.file(TARKKA_ROOT, TARKKA_FILE).starts_with('x'));
    type_then_leave(&mut harbor, &mut tarkka);
    assert!(app.file(HARBOR_ROOT, HARBOR_FILE).starts_with('x'));
}
```

## C06: `the_fake_reads_back_like_the_recent_file`

In `crates/model/src/fixtures/fake_recent.rs`.

```rust
/// Every launch test stands the fake in for `recent.toml`, so it has to read back the way the
/// file does.
#[test]
fn the_fake_reads_back_like_the_recent_file() {
    let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let project = |root: &str, seconds| RecentProject {
        root: root.into(),
        worktree: root.into(),
        opened: at(seconds),
    };
    let fake = FakeRecent::default();
    fake.write(&[project("/a", 100), project("/b", 200)]).unwrap();
    let roots: Vec<_> = fake.read().unwrap().into_iter().map(|it| it.root).collect();
    assert_eq!(roots, [PathBuf::from("/b"), "/a".into()]);
}
```

## C07: `the_projects_keys_work_after_a_click_on_the_title_bar`

In `crates/ui/tests/flows/focus.rs`.

```rust
#[gpui::test]
fn the_projects_keys_work_after_a_click_on_the_title_bar(cx: &mut TestAppContext) {
    let mut window = App::new(cx).with_shell().open(TARKKA);
    window.activate();
    let clicks: [(&str, Click); 4] = [
        ("the Run picker closed by Escape", |window| {
            window.click("run-pick");
            window.press(Key::Dismiss);
        }),
        ("the Run picker closed by a click", |window| {
            window.click("run-pick");
            window.click("run-pick");
        }),
        ("the empty title bar", click_empty_title_bar),
        // Last, since a run going hides the picker.
        ("Run", |window| window.click("run")),
    ];
    for (clicked, click) in clicks {
        window.click("rail:Changes");
        click(&mut window);
        window.press(Key::FilterFiles);
        assert!(
            window.shows("rail-selected:Files"),
            "Filter files did nothing after a click on {clicked}"
        );
    }
}
```

## C08: `a_keyword_typed_in_a_menu_is_searched_for_as_typed`

In `crates/ui/tests/flows/menus.rs`.

```rust
#[gpui::test]
fn a_keyword_typed_in_a_menu_is_searched_for_as_typed(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    window.click("project");
    window.type_text("branch:");
    window.press(Key::NextTab);
    assert!(window.shows("menu:Project"));
    assert!(!window.shows("keyword:branch:"));
}
```

## C09: `a_recent_file_from_a_newer_build_still_reads`

In `crates/config/src/recent.rs`.

```rust
#[test]
fn a_recent_file_from_a_newer_build_still_reads() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("harbor");
    fs::create_dir(&root).unwrap();
    let path = dir.path().join("recent.toml");
    fs::write(
        &path,
        format!("[[project]]\nroot = {root:?}\nworktree = {root:?}\nopened = 100\npinned = true\n"),
    )
    .unwrap();
    let read = RecentFile::new(path).read().unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].root, root);
}
```

## C10: `a_broken_git_keeps_the_reason_it_gave`

In `crates/model/src/git_problem.rs`.

```rust
#[test]
fn a_broken_git_keeps_the_reason_it_gave() {
    let problem = GitProblem::Broken {
        path: "/usr/bin/git".into(),
        reason: "xcrun: error: invalid active developer path".into(),
    };
    let GitProblem::Broken { reason, .. } = &problem else {
        panic!("not broken");
    };
    assert_eq!(reason, "xcrun: error: invalid active developer path");
}
```

## C11: `the_palettes_gear_opens_the_palettes_settings`

In `crates/ui/tests/flows/settings.rs`.

```rust
#[gpui::test]
fn the_palettes_gear_opens_the_palettes_settings(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    window.click("palette-settings");
    assert!(!window.shows("palette"));
    assert!(window.shows("rail-selected:Command palette"));
    assert!(window.shows("selected:Tabs"));
}
```

## C12: `a_write_reads_back_newest_first`

In `crates/config/src/recent.rs`.

```rust
#[test]
fn a_write_reads_back_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let roots = [dir.path().join("harbor"), dir.path().join("lantern")];
    for root in &roots {
        fs::create_dir(root).unwrap();
    }
    let file = RecentFile::new(dir.path().join("recent.toml"));
    let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let older = RecentProject {
        root: roots[0].clone(),
        worktree: roots[0].clone(),
        opened: at(100),
    };
    let newer = RecentProject {
        root: roots[1].clone(),
        worktree: roots[1].clone(),
        opened: at(200),
    };
    file.write(&[older.clone(), newer.clone()]).unwrap();
    assert_eq!(file.read().unwrap(), [newer, older]);
}
```

## C13: `reads_the_version_from_each_platforms_build`

In `crates/git/src/find.rs`.

```rust
#[test]
fn reads_the_version_from_each_platforms_build() {
    let read = |printed| parse_version(printed).map(|version| version.to_string());
    assert_eq!(read("git version 2.43.0\n").as_deref(), Some("2.43"));
    assert_eq!(
        read("git version 2.39.5 (Apple Git-154)\n").as_deref(),
        Some("2.39.5")
    );
    assert_eq!(
        read("git version 2.47.1.windows.2\n").as_deref(),
        Some("2.47.1")
    );
    assert_eq!(read("git version 2.48.0.rc1").as_deref(), Some("2.48"));
    assert_eq!(read("git version 2.50").as_deref(), Some("2.50"));
    assert_eq!(read("hub version 2.14.2"), None);
    assert_eq!(read("git version"), None);
}
```

## C14: `abort_merge_in_the_palette_ends_the_merge`

In `crates/ui/tests/flows/palette.rs`.

```rust
#[gpui::test]
fn abort_merge_in_the_palette_ends_the_merge(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(HARBOR);
    let merging = |app: &App| {
        let changes = app.changes(HARBOR_ROOT);
        (changes.merging().is_some(), changes.conflicted_count())
    };
    assert_eq!(merging(&app), (true, 2));
    window.pick_in_palette("abort merge");
    assert!(!window.shows("palette"));
    assert_eq!(merging(&app), (false, 0));
}
```

## C15: `advancing_past_the_last_ticket_panics`

In `crates/model/src/generation.rs`.

```rust
#[test]
#[should_panic(expected = "generation exhausted")]
fn advancing_past_the_last_ticket_panics() {
    let mut generation = Generation::<()> {
        current: usize::MAX,
        tag: PhantomData,
    };
    generation.advance();
}
```

## C16: `escape_closes_settings_after_a_click_on_the_title_bar`

In `crates/ui/tests/flows/focus.rs`.

```rust
#[gpui::test]
fn escape_closes_settings_after_a_click_on_the_title_bar(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.activate();
    window.press(Key::OpenSettings);
    click_empty_title_bar(&mut window);
    window.press(Key::Dismiss);
    assert!(!window.shows("settings-page"));
    assert!(window.focus_is_in(Area::Project));
}
```

## C17: `a_line_that_isnt_a_number_goes_nowhere`

In `crates/ui/tests/flows/windows.rs`.

```rust
#[gpui::test]
fn a_line_that_isnt_a_number_goes_nowhere(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.click("rail:Changes");
    go_to_line(&mut window, "twelve");
    assert!(window.shows("palette"));
}
```

## C18: `showing_a_project_again_keeps_one_entry_for_its_root`

In `crates/model/src/projects/recent.rs`.

```rust
#[gpui::test]
async fn showing_a_project_again_keeps_one_entry_for_its_root(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::new(vec![
        remembered("~/Projects/tarkka", "~/Projects/tarkka", 100),
        remembered("~/code/harbor", "~/code/harbor", 200),
    ]));
    let (projects, _) = launch(&recent, &[], cx).await;
    let tarkka = id(&projects, "~/Projects/tarkka", cx);
    for worktree in ["~/Projects/tarkka-wt/palette-scopes", "~/Projects/tarkka"] {
        projects.update(cx, |projects, cx| projects.shown(tarkka, worktree.into(), cx));
    }
    cx.run_until_parked();
    assert_eq!(
        roots(&recent),
        [PathBuf::from("~/Projects/tarkka"), "~/code/harbor".into()]
    );
}
```

## C19: `git_problem_and_git_version_are_reexported_from_the_crate_root`

In `crates/model/src/lib.rs`.

```rust
/// `GitProblem` and `GitVersion` moved here from the git crate. Code that named them through
/// `model` must keep compiling.
#[test]
fn git_problem_and_git_version_are_reexported_from_the_crate_root() {
    let _: fn(crate::git_problem::GitProblem) -> crate::GitProblem = |problem| problem;
    let _: fn(crate::git_problem::GitVersion) -> crate::GitVersion = |version| version;
}
```

## C20: `ctrl_g_goes_to_the_line_typed_in_the_palette`

In `crates/ui/tests/flows/windows.rs`.

```rust
#[gpui::test]
fn ctrl_g_goes_to_the_line_typed_in_the_palette(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    window.click("rail:Changes");
    window.press(Key::GoToLine);
    assert!(window.shows("keyword:line:"));
    window.type_text("12");
    window.press(Key::Confirm);
    assert!(!window.shows("palette"));
    assert!(window.shows("caret-line:12"));

    // A number past the end goes to the last line, and `:` in the palette sets the keyword too.
    let last = app.file(TARKKA_ROOT, TARKKA_FILE).split('\n').count();
    window.press(Key::OpenPalette);
    window.type_text(":99999");
    window.press(Key::Confirm);
    assert!(window.shows(&format!("caret-line:{last}")));
}
```

## C21: `the_run_button_shows_a_failure_as_soon_as_the_run_ends`

In `crates/ui/tests/flows/runs.rs`.

```rust
#[gpui::test]
fn the_run_button_shows_a_failure_as_soon_as_the_run_ends(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    pick(&mut window, FAILING);
    window.click("run");
    window.wait(A_FEW_FRAMES);
    assert!(window.shows("run-failed"), "not drawn failed");
    assert!(!window.shows("run-restart"), "still drawn running");
}
```

## C22: `the_reason_quoted_is_its_first_line_without_a_period`

In `crates/model/src/git_problem.rs`.

```rust
#[test]
fn the_reason_quoted_is_its_first_line_without_a_period() {
    let quoted = |reason: &str| {
        reason
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .trim_end_matches('.')
            .to_owned()
    };
    assert_eq!(quoted("\n  fatal: bad config.\nsecond"), "fatal: bad config");
    assert_eq!(quoted(""), "");
}
```

## C23: `tab_in_a_menu_leaves_the_selected_row_selected`

In `crates/ui/tests/flows/menus.rs`.

```rust
#[gpui::test]
fn tab_in_a_menu_leaves_the_selected_row_selected(cx: &mut TestAppContext) {
    let (_, mut window) = harbor(cx);
    window.click("worktrees");
    window.press(Key::Down);
    window.press(Key::NextTab);
    window.press(Key::Confirm);
    assert!(window.shows("branch:agent/settings-search"));
}
```

## C24: `the_palettes_gear_opens_settings`

In `crates/ui/tests/flows/palette.rs`.

```rust
#[gpui::test]
fn the_palettes_gear_opens_settings(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.press(Key::OpenPalette);
    assert!(window.shows("palette"));
    assert!(!window.shows("settings-page"));
    window.click("palette-settings");
    assert!(window.shows("settings-page"));
    assert!(!window.shows("palette"));
}
```

## C25: `a_recent_file_that_isnt_toml_is_an_error`

In `crates/config/src/recent.rs`.

```rust
#[test]
fn a_recent_file_that_isnt_toml_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recent.toml");
    fs::write(&path, "[[project]\nroot = ").unwrap();
    assert!(RecentFile::new(path).read().is_err());
}
```

## C26: `launch_shows_a_spinner_once_slow_then_the_worktree_it_opened`

In `crates/ui/tests/flows/windows.rs`.

```rust
#[gpui::test]
fn launch_shows_a_spinner_once_slow_then_the_worktree_it_opened(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.launch(HARBOR, HARBOR_ROOT, Duration::from_secs(1));
    assert!(!window.shows("launch-spinner"));
    window.wait(SLOW_LAUNCH);
    assert!(window.shows("launch-spinner"));
    assert!(!window.shows("project:harbor"));
    window.wait(Duration::from_secs(1));
    assert!(!window.shows("launch-spinner"));
    assert!(window.shows("project:harbor"));
}
```

## C27: `the_minimum_is_the_first_git_with_worktree_list_z`

In `crates/model/src/git_problem.rs`.

```rust
#[test]
fn the_minimum_is_the_first_git_with_worktree_list_z() {
    assert_eq!(GitVersion::MINIMUM, GitVersion::new(2, 36, 0));
}
```

## C28: `a_project_whose_root_is_gone_is_left_out`

In `crates/config/src/recent.rs`.

```rust
#[test]
fn a_project_whose_root_is_gone_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let file = RecentFile::new(dir.path().join("recent.toml"));
    let gone = RecentProject {
        root: dir.path().join("gone"),
        worktree: dir.path().join("gone"),
        opened: SystemTime::UNIX_EPOCH,
    };
    file.write(&[gone]).unwrap();
    assert_eq!(file.read().unwrap(), []);
}
```

## C29: `a_root_listed_twice_reads_as_two_projects`

In `crates/config/src/recent.rs`.

```rust
#[test]
fn a_root_listed_twice_reads_as_two_projects() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("harbor");
    fs::create_dir(&root).unwrap();
    let path = dir.path().join("recent.toml");
    let entry =
        |opened| format!("[[project]]\nroot = {root:?}\nworktree = {root:?}\nopened = {opened}\n");
    fs::write(&path, entry(100) + &entry(200)).unwrap();
    let read = RecentFile::new(path).read().unwrap();
    assert_eq!(read.len(), 2);
    assert!(read[0].opened > read[1].opened);
}
```

## C30: `escape_closes_the_run_picker`

In `crates/ui/tests/flows/runs.rs`.

```rust
#[gpui::test]
fn escape_closes_the_run_picker(cx: &mut TestAppContext) {
    let (_, mut window) = running(cx);
    window.click("run-pick");
    assert!(window.focus_is_in(Area::Menu));
    window.press(Key::Dismiss);
    assert!(!window.shows("run-edit"));
    assert!(window.focus_is_in(Area::Project));
}
```
