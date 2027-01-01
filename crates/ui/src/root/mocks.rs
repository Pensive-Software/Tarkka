//! The root view's mocks: the window at launch, the landing screen, a project, and what opens over
//! them.

use std::{
    ops::RangeInclusive,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use components::RunAction;
use gpui::{AnyView, App, AppContext as _, Context, Entity, Window, div, prelude::*};
use mock::Mock;
use model::{
    CommentedCode, CommentsOn, Desktop, DiffLine, ForgeRepository, GitBackend as _, ItemAction,
    ItemIcon, ItemTone, Notice, Operation, Origin, Projects, ReviewComment, ReviewPlace,
    ReviewThread, Rope, Runs, ServerItem, ServerProgress, Source, Terminals, UnsentComment,
    UnsentPage, UnsentSummary, UpdateStatus, Updates,
    fixtures::{
        self, CONFLICTED_SAMPLE, FailingRead, FakeGit, FakePty, FakeUpdates, HARBOR, HARBOR_ROOT,
        TARKKA, TARKKA_DETACHED, TARKKA_ROOT,
    },
};
use theme::{Theme, dp};

use super::{
    ButtonMenu, Launch, RunControl, Screen, Tarkka,
    making::Made,
    quitting::{Asks, Leaving, Quitting, comments::Unsent},
    update_button::UpdateControl,
};
use crate::{
    editor::{SAVE, SaveMode},
    mock_window,
    palette::{OpenOn, Tab, TitleMenu},
    popover::PopoverHost,
    project::MainView,
    read_error::RunFix,
    settings::SettingsView,
    terminal::mocks::{later, sample_runs},
};

impl Tarkka {
    pub(crate) fn settings_view(&self) -> Option<Entity<SettingsView>> {
        Some(self.settings.as_ref()?.view.clone())
    }

    fn show_cloning(&mut self, name: &str, cx: &mut App) {
        let operation = Operation::Clone {
            url: format!("https://github.com/zed-industries/{name}.git"),
            path: PathBuf::from("~/Projects").join(name),
        };
        self.projects
            .update(cx, |projects, _| projects.show_running(operation));
    }

    fn show_clone_failed(&mut self, url: &str, error: &str) {
        // Only the URL shows in the notice.
        let operation = Operation::Clone {
            url: url.into(),
            path: PathBuf::new(),
        };
        let notice = operation.failed(&anyhow::anyhow!(error.to_owned()));
        self.made_notice.show_lasting(Made::Clone, notice);
    }

    /// Shows the shown worktree's language server doing `progress`, as if it had just said so.
    fn show_language_server_work(&mut self, progress: ServerProgress, cx: &mut App) {
        let Some((_, worktree)) = self.shown_worktree(cx) else {
            return;
        };
        let worktree = worktree.to_path_buf();
        self.projects.update(cx, |projects, cx| {
            projects.show_language_server_work(&worktree, fixtures::FAKE_SERVER, progress, cx)
        });
    }
}

/// The tarkka project's window, where rust-analyzer and java-next say in the title bar that the
/// build failed, that there's no JDK and which Java the project is for.
fn server_items(
    setup: fn(&mut Tarkka, &mut Window, &mut Context<Tarkka>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let item = |label: &str, icon, tone| ServerItem {
        id: label.into(),
        label: label.into(),
        icon,
        tone,
        description: None,
        actions: Vec::new(),
    };
    let build_failed = ServerItem {
        description: Some(format!(
            "The libraries are guessed from the build files. It said:\n```\n{}```",
            MAVEN_SAID.repeat(4)
        )),
        actions: vec![ItemAction {
            id: "retry".into(),
            label: "Retry build".into(),
        }],
        ..item("Build failed", Some(ItemIcon::Build), ItemTone::Warning)
    };
    let java = vec![
        item("Java 21", Some(ItemIcon::Version), ItemTone::Neutral),
        build_failed.clone(),
        ServerItem {
            description: Some("Without one there's no class library, such as `String`.".into()),
            ..item("No JDK", None, ItemTone::Error)
        },
    ];
    let view = mock_window::tarkka(Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        if let Some((_, worktree)) = tarkka.shown_worktree(cx) {
            let worktree = worktree.to_path_buf();
            let [_, java_next] = fixtures::FAKE_JAVA_SERVERS;
            tarkka.projects.update(cx, |projects, cx| {
                projects.show_language_server_items(&worktree, java_next, java, cx);
                let rust = vec![build_failed];
                projects.show_language_server_items(&worktree, fixtures::FAKE_SERVER, rust, cx);
            });
        }
        setup(tarkka, window, cx);
    });
    view.into()
}

const MAVEN_SAID: &str = "\
[ERROR] Failed to execute goal on project harbor-api: Could not resolve dependencies for project \
com.example:harbor-api:jar:1.4.0-SNAPSHOT
[ERROR] dependency: com.example:harbor-client:jar:1.4.0-SNAPSHOT (compile)
[ERROR]     Could not find artifact com.example:harbor-client:jar:1.4.0-SNAPSHOT in central \
(https://repo.maven.apache.org/maven2)
";

/// The landing screen on a computer without Git.
fn without_git(shells: FakePty, window: &mut Window, cx: &mut App) -> Entity<Tarkka> {
    crate::declare_settings(cx);
    mock_window::set_terminals_on(shells, cx);
    cx.set_global(Desktop {
        home: Some("~".into()),
        ..Desktop::default()
    });
    let git = FakeGit::failing(FailingRead::NoGit);
    let projects = cx.new(|_| Projects::new(Arc::new(git)));
    projects.update(cx, |projects, cx| projects.check_git(cx).detach());
    #[expect(clippy::disallowed_methods, reason = "the mock draws the whole window")]
    cx.new(|cx| Tarkka::new(projects, None, window, cx))
}

fn project(window: &mut Window, cx: &mut App) -> AnyView {
    mock_window::tarkka(Some(TARKKA), window, cx).into()
}

fn palette(window: &mut Window, cx: &mut App) -> AnyView {
    let view = mock_window::tarkka(Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        tarkka.open_palette(OpenOn::Tab(Tab::All), window, cx)
    });
    view.into()
}

/// Harbor's window on the worktrees agents left behind, with `menu` open under the title bar on
/// the row at `selected`.
fn title_menu(menu: TitleMenu, selected: usize, window: &mut Window, cx: &mut App) -> AnyView {
    let view = mock_window::tarkka_on(fixtures::leftover_projects(cx), Some(HARBOR), window, cx);
    view.update(cx, |tarkka, cx| {
        tarkka.open_palette(OpenOn::Menu(menu), window, cx);
        tarkka
            .palette
            .update(cx, |palette, _| palette.select(selected));
    });
    view.into()
}

/// The worktree menu alone. It opens again once a row or Escape closes it, on the worktree that was
/// picked.
fn worktree_menu(window: &mut Window, cx: &mut App) -> AnyView {
    let tarkka = title_menu(TitleMenu::Worktrees, 2, window, cx);
    let tarkka = tarkka.downcast::<Tarkka>().expect("it is one");
    let reopened = window.observe(&tarkka, cx, |tarkka, window, cx| {
        tarkka.update(cx, |tarkka, cx| {
            let project = tarkka.screen.project();
            if project.is_some_and(|project| project.palette.is_none()) {
                tarkka.open_palette(OpenOn::Menu(TitleMenu::Worktrees), window, cx);
            }
        })
    });
    reopened.detach();
    let draw = move |cx: &App| {
        let menu = tarkka.read(cx).palette.clone();
        let menu = div().flex().flex_col().max_h_full().child(menu);
        div()
            .flex()
            .size_full()
            .justify_center()
            .items_start()
            .p(dp(16.))
            .child(menu)
            .into_any_element()
    };
    mock_window::alone(draw, cx)
}

/// The tarkka project's window, where the title bar's button started the sample shell after a
/// file was opened, and `cargo test` was typed in it. Then `setup` sets it up further.
fn terminal(
    setup: fn(&mut Tarkka, &mut Window, &mut Context<Tarkka>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    mock_window::set_terminals(cx);
    let view = mock_window::tarkka(Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        main_view(tarkka, cx).update(cx, |main_view, cx| {
            main_view.select_uncommitted(1, cx);
            main_view.show_last_terminal(window, cx);
            if let Some(terminal) = main_view.shown_terminal(cx) {
                terminal.update(cx, |terminal, cx| {
                    terminal.write(b"cargo test palette\r", cx)
                });
            }
        });
        setup(tarkka, window, cx);
    });
    view.into()
}

/// The Run button's menu on tarkka's configurations and a long list of scripts, with `typed` in its
/// field.
fn run_menu(typed: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    let projects = fixtures::packaged_projects(fixtures::MANY_SCRIPTS, cx);
    let view = mock_window::tarkka_on(projects, Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        tarkka.open_run_menu(window, cx);
        (tarkka.run_find).update(cx, |find, cx| find.set_text(typed, cx));
    });
    view.into()
}

/// The tarkka project's window while the sample update is this far along, set up further by
/// `setup`.
fn update(
    status: UpdateStatus,
    setup: fn(&mut Tarkka, &mut Window, &mut Context<Tarkka>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let updates = cx.new(|_| {
        let mut updates = Updates::new(None);
        updates.show(FakeUpdates::update(), status);
        updates
    });
    Updates::set_global(updates, cx);
    let view = mock_window::tarkka(Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| setup(tarkka, window, cx));
    view.into()
}

/// Files typed in, by the root of the worktree they're in.
type Typed = &'static [(&'static str, &'static [&'static str])];

/// The tarkka project's window under Manual saving, with its first files open, asking to quit after
/// each of `typed` was typed in. With `changed`, another program changed them too, and the save
/// that was asked for failed.
fn quitting(typed: Typed, changed: bool, window: &mut Window, cx: &mut App) -> AnyView {
    SAVE.set(SaveMode::Manual, cx);
    let git = Arc::new(FakeGit::default());
    let mut projects = fixtures::trusting(git.clone());
    projects.as_of = Some(fixtures::as_of());
    let view = mock_window::tarkka_on(projects, Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        let opening = tarkka.projects.update(cx, |projects, cx| {
            let opening = typed.iter().flat_map(|(root, paths)| {
                let paths = paths.iter().map(PathBuf::from);
                projects.open_files(Path::new(root), &Source::Uncommitted, paths, cx)
            });
            opening.collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            for opening in opening {
                if let Some(document) = opening.await.document() {
                    document.update(cx, |document, cx| document.edit(0..0, "// TODO: ", cx));
                }
            }
            // The changes are read by now, which say what the tabs can show.
            this.update(cx, |tarkka, cx| {
                main_view(tarkka, cx).update(cx, |main_view, cx| {
                    for index in [1, 2, 3, 0] {
                        main_view.select_uncommitted(index, cx);
                    }
                });
            })
            .ok();
            if changed {
                for (root, paths) in typed {
                    for path in *paths {
                        git.write_file(Path::new(root), Path::new(path), b"elsewhere")
                            .expect("the fake writes any file");
                    }
                }
            }
            this.update_in(cx, |tarkka, window, cx| match changed {
                true => tarkka.save_then_quit(Leaving::Close, window, cx),
                false => {
                    let (leaving, asks) = (Leaving::Close, Asks::Unsaved);
                    tarkka.ask_before_quitting(Quitting { leaving, asks }, window, cx)
                }
            })
            .ok();
        })
        .detach();
    });
    view.into()
}

fn unsent(path: &str, lines: RangeInclusive<usize>, text: &str) -> UnsentComment {
    let place = ReviewPlace::Lines {
        first: DiffLine::New(lines.start() - 1),
        last: DiffLine::New(lines.end() - 1),
    };
    UnsentComment {
        thread: ReviewThread::local(path.into(), place, vec![ReviewComment::local("You", text)]),
        code: Some(CommentedCode {
            lines: lines.map(|line| DiffLine::New(line - 1)).collect(),
            diff: String::new(),
            old: Rope::default(),
            new: Rope::default(),
        }),
        included: true,
        changes: None,
    }
}

fn summary(may_be_sent: bool) -> UnsentSummary {
    UnsentSummary {
        text: "Two small things, nothing that has to wait.".into(),
        may_be_sent,
    }
}

/// The tarkka project's window, asking what `asks` does before it quits while a pull request has a
/// comment that wasn't sent, once `with` changed that, and when there are `several`, so do a commit
/// and another project.
fn quitting_with_comments(
    asks: Asks,
    several: bool,
    with: fn(&mut UnsentPage),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let mut on_pull = UnsentPage {
        on: CommentsOn::PullRequest {
            repository: ForgeRepository {
                remote: "github.com/harbor/ferry".into(),
                path: "harbor/ferry".into(),
                issues: "https://github.com/harbor/ferry/issues/".into(),
            },
            number: 418,
        },
        title: "Hold boats for late trains".into(),
        summary: None,
        comments: vec![unsent(
            "crates/ferry/src/hold.rs",
            8..=10,
            "Read these three in one go, so a train can't move between them.",
        )],
    };
    with(&mut on_pull);
    let on_changes = |root: &str, source, comment| UnsentPage {
        on: CommentsOn::Changes {
            worktree: root.into(),
            source,
        },
        title: String::new(),
        summary: None,
        comments: vec![comment],
    };
    let palette = unsent(
        "crates/components/src/palette.rs",
        13..=13,
        "Does Dense still fit two lines here?",
    );
    let layout = unsent(LAYOUT, 41..=41, "Name this for what it measures.");
    let elsewhere = [
        on_changes(TARKKA_ROOT, Source::Commit("5e35ea9".into()), palette),
        on_changes(HARBOR_ROOT, Source::Uncommitted, layout),
    ];
    let mut projects = fixtures::projects(cx);
    projects.keep_unsent(on_pull);
    for page in elsewhere.into_iter().filter(|_| several) {
        projects.keep_unsent(page);
    }
    let view = mock_window::tarkka_on(projects, Some(TARKKA), window, cx);
    view.update(cx, |tarkka, cx| {
        let leaving = Leaving::Close;
        tarkka.ask_before_quitting(Quitting { leaving, asks }, window, cx)
    });
    view.into()
}

const ROW: &str = "crates/components/src/palette/row.rs";
const SCOPE: &str = "crates/components/src/palette/scope.rs";
const COLORS: &str = "crates/theme/src/colors.rs";
const LAYOUT: &str = "src/gui/layout.rs";

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("root", "empty", |window, cx| {
            crate::declare_settings(cx);
            let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
            #[expect(clippy::disallowed_methods, reason = "the mock draws the whole window")]
            let root = cx.new(|cx| Tarkka::new(projects, None, window, cx));
            root.into()
        }),
        mock_window::mock("root", "launching_slow", |w, cx| {
            // Without the timer that moves it on.
            crate::declare_settings(cx);
            let projects = cx.new(|cx| fixtures::projects(cx));
            let launching = cx.new(|cx| {
                let mut tarkka = Tarkka::blank(projects, w, cx);
                tarkka.screen = Screen::Launching(Launch::Slow);
                tarkka
            });
            launching.into()
        }),
        mock_window::mock("root", "landing", |w, cx| {
            mock_window::tarkka(None, w, cx).into()
        }),
        mock_window::mock("root", "git_missing", |w, cx| {
            without_git(FakePty::default(), w, cx).into()
        }),
        mock_window::mock("root", "git_installing", |w, cx| {
            let view = without_git(FakePty::until_interrupted(), w, cx);
            let fix = RunFix("brew install git".into());
            view.update(cx, |tarkka, cx| tarkka.run_fix(&fix, w, cx));
            view.into()
        }),
        mock_window::mock("root", "project", project),
        mock_window::fixed("root", "project_light", |w, cx| {
            cx.set_global(Theme::tarkka_light());
            project(w, cx)
        }),
        mock_window::fixed("root", "project_paper", |w, cx| {
            cx.set_global(Theme::tarkka_paper());
            project(w, cx)
        }),
        mock_window::mock("root", "detached_head", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| {
                tarkka.show_worktree(TARKKA, TARKKA_DETACHED.into(), w, cx)
            });
            view.into()
        }),
        mock_window::mock("root", "trust_asking", |w, cx| {
            mock_window::untrusted(Some(TARKKA), w, cx).into()
        }),
        // The demo configuration, two minutes after it panicked.
        mock_window::mock("root", "run_log", |window, cx| {
            let runs = sample_runs(cx);
            let view = mock_window::tarkka(Some(TARKKA), window, cx);
            view.update(cx, |tarkka, cx| {
                tarkka.run_action(RunAction::Choose(1), window, cx);
                if let Some((worktree, config)) = tarkka.shown_config(cx) {
                    runs.update(cx, |runs, cx| runs.run(&worktree, &config, None, cx));
                }
                tarkka.run_action(RunAction::OpenLog, window, cx);
            });
            later(&runs, "demo", cx);
            view.into()
        }),
        mock_window::mock("root", "run_menu", |w, cx| run_menu("", w, cx)),
        mock_window::mock("root", "run_menu_found", |w, cx| run_menu("test:", w, cx)),
        mock_window::mock("root", "run_menu_nothing_found", |w, cx| {
            run_menu("deploy", w, cx)
        }),
        mock_window::mock("root", "run_needs_desktop", |w, cx| {
            let runs = cx.new(|_| Runs::new(None));
            Runs::set_global(runs, cx);
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| tarkka.run_action(RunAction::Run, w, cx));
            view.update(cx, |tarkka, _| {
                let notice = tarkka.run_notice.on(RunControl).cloned();
                tarkka.run_notice.show_lasting(RunControl, notice.unwrap());
            });
            view.into()
        }),
        mock_window::mock("root", "terminal", |w, cx| terminal(|_, _, _| {}, w, cx)),
        // The terminal's tab closed 3 seconds ago, and Undo offered until its shell ends.
        mock_window::mock("root", "terminal_closed", |w, cx| {
            fn close(tarkka: &mut Tarkka, window: &mut Window, cx: &mut Context<Tarkka>) {
                main_view(tarkka, cx)
                    .update(cx, |main_view, cx| main_view.close_shown_tab(window, cx));
                Terminals::global(cx).update(cx, |terminals, cx| {
                    terminals.closed_ago(Duration::from_secs(3), cx)
                });
            }
            terminal(close, w, cx)
        }),
        // A second terminal started, and the menu open over it.
        mock_window::mock("root", "terminal_menu", |w, cx| {
            let open_menu = |tarkka: &mut Tarkka, window: &mut Window, cx: &mut Context<Tarkka>| {
                main_view(tarkka, cx)
                    .update(cx, |main_view, cx| main_view.open_terminal(window, cx));
                tarkka.open_popover(ButtonMenu::Terminals, window, cx);
            };
            terminal(open_menu, w, cx)
        }),
        mock_window::mock("root", "palette", palette),
        mock_window::fixed("root", "palette_light", |w, cx| {
            cx.set_global(Theme::tarkka_light());
            palette(w, cx)
        }),
        mock_window::mock("root", "menu_project", |w, cx| {
            title_menu(TitleMenu::Project, 1, w, cx)
        }),
        mock_window::mock("root", "menu_branch", |w, cx| {
            title_menu(TitleMenu::Branch, 0, w, cx)
        }),
        mock_window::website("worktrees", worktree_menu),
        mock_window::mock("root", "menu_worktrees", |w, cx| {
            // On fix/tooltip-clip, which is merged.
            title_menu(TitleMenu::Worktrees, 2, w, cx)
        }),
        mock_window::mock("root", "cloning", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| tarkka.show_cloning("zed", cx));
            view.into()
        }),
        mock_window::mock("root", "language_server_indexing", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            view.update(cx, |tarkka, cx| {
                tarkka.show_language_server_work(
                    ServerProgress {
                        title: "Indexing".into(),
                        message: Some("120/400 (serde)".into()),
                        fraction: Some(0.3),
                    },
                    cx,
                )
            });
            view.into()
        }),
        // Beside the work one of them is doing.
        mock_window::mock("root", "language_server_items", |w, cx| {
            let index = |tarkka: &mut Tarkka, _: &mut Window, cx: &mut Context<Tarkka>| {
                let indexing = ServerProgress {
                    title: "Indexing".into(),
                    message: None,
                    fraction: Some(0.3),
                };
                tarkka.show_language_server_work(indexing, cx)
            };
            server_items(index, w, cx)
        }),
        mock_window::mock("root", "language_server_items_open", |w, cx| {
            let open = |tarkka: &mut Tarkka, window: &mut Window, cx: &mut Context<Tarkka>| {
                tarkka.open_popover(ButtonMenu::ServerItems, window, cx)
            };
            server_items(open, w, cx)
        }),
        mock_window::mock("root", "clone_failed", |w, cx| {
            let view = mock_window::tarkka(Some(TARKKA), w, cx);
            let error = "`git clone --quiet -- https://github.com/zed-industries/zed.git \
                ~/Projects/zed` failed in ~/Projects: fatal: could not read Username for \
                'https://github.com': terminal prompts disabled";
            let url = "https://github.com/zed-industries/zed.git";
            view.update(cx, |tarkka, _| tarkka.show_clone_failed(url, error));
            view.into()
        }),
        mock_window::mock("root", "update_available", |w, cx| {
            let changelog = |tarkka: &mut Tarkka, _: &mut Window, cx: &mut Context<Tarkka>| {
                tarkka.show_changelog(true, cx);
            };
            update(UpdateStatus::Available, changelog, w, cx)
        }),
        mock_window::mock("root", "update_downloading", |w, cx| {
            update(UpdateStatus::Downloading(0.45), |_, _, _| {}, w, cx)
        }),
        mock_window::mock("root", "update_failed", |w, cx| {
            let fail = |tarkka: &mut Tarkka, _: &mut Window, _: &mut Context<Tarkka>| {
                let error = anyhow::anyhow!("Network error: Http error: timeout: global");
                let failed = FakeUpdates::update().download_failed();
                let notice = Notice::failed(failed, Origin::Update, &error);
                (tarkka.updating.notice).show_lasting(UpdateControl, notice);
            };
            update(UpdateStatus::Available, fail, w, cx)
        }),
        mock_window::mock("root", "update_another_open", |w, cx| {
            let ask = |tarkka: &mut Tarkka, window: &mut Window, cx: &mut Context<Tarkka>| {
                let (leaving, asks) = (Leaving::Update, Asks::Another);
                tarkka.ask_before_quitting(Quitting { leaving, asks }, window, cx);
            };
            update(UpdateStatus::Downloaded, ask, w, cx)
        }),
        mock_window::mock("root", "quit_unsaved", |w, cx| {
            quitting(&[(TARKKA_ROOT, &[ROW])], false, w, cx)
        }),
        mock_window::mock("root", "quit_unsaved_several", |w, cx| {
            quitting(&[(TARKKA_ROOT, &[ROW, SCOPE, COLORS])], false, w, cx)
        }),
        // More than the list shows at once.
        mock_window::mock("root", "quit_unsaved_many", |w, cx| {
            let typed: Typed = &[
                (
                    TARKKA_ROOT,
                    &[
                        ROW,
                        SCOPE,
                        COLORS,
                        "crates/components/src/palette.rs",
                        "crates/ui/src/root.rs",
                        "docs/design.md",
                    ],
                ),
                (HARBOR_ROOT, &[LAYOUT, CONFLICTED_SAMPLE]),
            ];
            quitting(typed, false, w, cx)
        }),
        mock_window::mock("root", "quit_unsaved_elsewhere", |w, cx| {
            quitting(&[(HARBOR_ROOT, &[LAYOUT])], false, w, cx)
        }),
        mock_window::mock("root", "quit_save_failed", |w, cx| {
            quitting(&[(TARKKA_ROOT, &[ROW])], true, w, cx)
        }),
        mock_window::mock("root", "quit_comments", |w, cx| {
            quitting_with_comments(Asks::Comments, true, |_| {}, w, cx)
        }),
        mock_window::mock("root", "quit_comment", |w, cx| {
            quitting_with_comments(Asks::Comments, false, |_| {}, w, cx)
        }),
        mock_window::mock("root", "quit_summary", |w, cx| {
            let with = |page: &mut UnsentPage| {
                page.summary = Some(summary(false));
                page.comments.clear();
            };
            quitting_with_comments(Asks::Comments, false, with, w, cx)
        }),
        mock_window::mock("root", "quit_summary_and_comment", |w, cx| {
            let with = |page: &mut UnsentPage| page.summary = Some(summary(false));
            quitting_with_comments(Asks::Comments, false, with, w, cx)
        }),
        mock_window::mock("root", "quit_summary_may_be_sent", |w, cx| {
            let with = |page: &mut UnsentPage| {
                page.summary = Some(summary(true));
                page.comments.clear();
            };
            quitting_with_comments(Asks::Comments, false, with, w, cx)
        }),
        mock_window::mock("root", "quit_comments_copied", |w, cx| {
            let copied = Unsent {
                summaries: 0,
                comments: 3,
            };
            quitting_with_comments(Asks::Copied(copied), true, |_| {}, w, cx)
        }),
    ]
}

fn main_view(tarkka: &Tarkka, cx: &App) -> Entity<MainView> {
    let project = tarkka
        .project_view()
        .expect("the window opens on a project");
    project.read(cx).main_view().clone()
}
