use std::sync::Arc;

use gpui::TestAppContext;
use model::{
    DrawnSvg, ForgeProblem, GitBackend as _, Notices,
    fixtures::{self, FakeForge, FakeGit, TARKKA_ROOT},
};

use super::*;
use crate::test_support::init;

fn key(at: usize) -> ImageKey {
    ImageKey {
        from: ImagesFrom::Forge(ForgeRepository {
            remote: "github.com/harbor/ferry".into(),
            path: "harbor/ferry".into(),
            issues: "https://github.com/harbor/ferry/issues/".into(),
        }),
        source: format!("https://harbor.example/{at}.png"),
    }
}

fn find(store: &Entity<ImageStore>, at: usize, cx: &mut TestAppContext) -> Found {
    store.read_with(cx, |store, _| store.find(&key(at)))
}

fn store(forge: &Arc<FakeForge>, cx: &mut TestAppContext) -> Entity<ImageStore> {
    init(cx);
    let forge = forge.clone();
    cx.update(|cx| {
        let lists = cx.new(|_| PullRequestLists::new(Some(forge)));
        PullRequestLists::set_global(lists, cx);
        ImageStore::global(cx)
    })
}

/// Draws those images as one frame does, and lets what that starts end.
fn draw(
    store: &Entity<ImageStore>,
    images: impl IntoIterator<Item = usize>,
    cx: &mut TestAppContext,
) {
    store.update(cx, |store, cx| {
        for at in images {
            store.drawn(key(at), cx);
        }
    });
    cx.run_until_parked();
}

fn loaded(store: &Entity<ImageStore>, at: usize, cx: &mut TestAppContext) -> bool {
    matches!(find(store, at, cx), Found::Loaded { .. })
}

#[gpui::test]
fn an_image_drawn_twice_is_read_once(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let store = store(&forge, cx);
    draw(&store, [0, 0], cx);
    draw(&store, [0], cx);
    assert!(loaded(&store, 0, cx));
    assert_eq!(forge.images_read().len(), 1);
}

#[gpui::test]
fn only_a_few_load_at_once_and_the_others_when_they_re_drawn_again(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let store = store(&forge, cx);
    draw(&store, 0..LOADING_AT_ONCE + 2, cx);
    assert_eq!(forge.images_read().len(), LOADING_AT_ONCE);
    draw(&store, 0..LOADING_AT_ONCE + 2, cx);
    assert!(loaded(&store, LOADING_AT_ONCE + 1, cx));
}

#[gpui::test]
fn a_failed_image_is_tried_again_later_and_never_a_notice(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let store = store(&forge, cx);
    forge.fail(Some(ForgeProblem::Offline));
    draw(&store, [0], cx);
    forge.fail(None);
    draw(&store, [0], cx);
    assert_eq!(forge.images_read().len(), 1);

    cx.executor().advance_clock(TRY_AGAIN_AFTER);
    store.update(cx, |store, cx| store.drawn(key(0), cx));
    let found = find(&store, 0, cx);
    assert!(matches!(found, Found::Failed), "it stays as small");
    cx.run_until_parked();
    assert!(loaded(&store, 0, cx));
    let notices = cx.update(|cx| Notices::global(cx).read(cx).held().len());
    assert_eq!(notices, 0);
}

#[gpui::test]
fn a_file_that_cant_be_shown_isnt_read_again(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let store = store(&forge, cx);
    let file = ImageKey {
        source: "https://harbor.example/1.zip".into(),
        ..key(1)
    };
    for _ in 0..2 {
        store.update(cx, |store, cx| store.drawn(file.clone(), cx));
        cx.run_until_parked();
        cx.executor().advance_clock(TRY_AGAIN_AFTER);
    }
    assert_eq!(forge.images_read().len(), 1);
}

#[gpui::test]
fn what_went_off_the_screen_first_is_let_go_of_but_keeps_its_size(cx: &mut TestAppContext) {
    let store = store(&Arc::new(FakeForge::default()), cx);
    draw(&store, [0], cx);
    let Found::Loaded { picture, .. } = find(&store, 0, cx) else {
        panic!("it loads");
    };
    let fit = MOST_KEPT / picture.image.as_bytes(0).unwrap().len();
    for at in 1..=fit {
        cx.executor().advance_clock(TOGETHER * 2);
        // The second stays on the screen.
        draw(&store, [1, at], cx);
    }
    assert!(loaded(&store, 1, cx));
    assert!(loaded(&store, fit, cx));
    let found = find(&store, 0, cx);
    let own = Some((picture.width, picture.height));
    assert!(matches!(found, Found::Waiting { size, .. } if size == own));
}

#[gpui::test]
fn thumbnails_outlast_their_pictures_and_keep_none(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let store = store(&forge, cx);
    draw(&store, [0], cx);
    let one = store.read_with(cx, |store, _| store.0[&key(0)].bytes());
    let count = MOST_KEPT / one + 3;
    // Enough frames for all of them to load, and more after that.
    for _ in 0..count {
        store.update(cx, |store, cx| {
            store.drawn(key(0), cx);
            for at in 1..count {
                store.drawn_small(key(at), cx);
            }
        });
        cx.run_until_parked();
    }
    store.read_with(cx, |store, _| {
        assert!((1..count).all(|at| store.thumbnail(&key(at)).is_some()));
        assert!(store.0.values().map(Kept::bytes).sum::<usize>() <= MOST_KEPT);
    });
    assert!(loaded(&store, 0, cx), "it's on the screen");
    assert_eq!(forge.images_read().len(), count, "each is read once");
}

#[gpui::test]
fn an_svg_that_couldnt_be_drawn_is_tried_again_and_shows_at_its_own_size(cx: &mut TestAppContext) {
    let store = store(&Arc::new(FakeForge::default()), cx);
    let badge = ImageKey {
        source: "https://harbor.example/badge.svg".into(),
        ..key(0)
    };
    cx.update(|cx| cx.set_global(SvgDrawer(|_, _| None)));
    store.update(cx, |store, cx| store.drawn(badge.clone(), cx));
    cx.run_until_parked();
    assert!(store.read_with(cx, |store, _| matches!(store.find(&badge), Found::Failed)));

    cx.update(|cx| {
        cx.set_global(SvgDrawer(|_, _| {
            Some(DrawnSvg {
                pixels: [255, 128, 0, 255].repeat(4 * 2),
                resolution: (4, 2),
                width: 2,
                height: 1,
            })
        }))
    });
    cx.executor().advance_clock(TRY_AGAIN_AFTER);
    store.update(cx, |store, cx| store.drawn(badge.clone(), cx));
    cx.run_until_parked();
    store.read_with(cx, |store, _| {
        let Found::Loaded { picture, .. } = store.find(&badge) else {
            panic!("it loads");
        };
        assert_eq!(picture.image.as_bytes(0).unwrap()[..4], [0, 128, 255, 255]);
        assert_eq!(store.facts(&badge).unwrap(), "2 × 1, 6 B, SVG");
    });
}

#[gpui::test]
fn a_worktrees_images_are_read_from_it_and_never_from_outside(cx: &mut TestAppContext) {
    let store = store(&Arc::new(FakeForge::default()), cx);
    let git = FakeGit::default();
    let image = include_bytes!("../../../model/src/fixtures/pictures/ours.png");
    for path in ["ferry.png", "../ferry.png"] {
        git.write_file(TARKKA_ROOT.as_ref(), path.as_ref(), image)
            .unwrap();
    }
    let projects = cx.new(|cx| fixtures::projects_with_first(git, Vec::new(), cx));
    let mut shows = |source: &str| {
        let key = ImageKey {
            from: ImagesFrom::Worktree(projects.downgrade(), TARKKA_ROOT.into()),
            source: source.into(),
        };
        store.update(cx, |store, cx| store.drawn(key.clone(), cx));
        cx.run_until_parked();
        store.read_with(cx, |store, _| {
            matches!(store.find(&key), Found::Loaded { .. })
        })
    };
    assert!(shows("ferry.png"));
    assert!(!shows("../ferry.png"));
}
