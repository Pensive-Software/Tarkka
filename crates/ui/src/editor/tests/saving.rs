use std::path::Path;

use gpui::TestAppContext;
use model::{
    GitBackend, Version,
    fixtures::{FakeGit, TARKKA_ROOT},
};

use super::*;
use crate::editor::{keys::Save, saving::AUTO_SAVE_DELAY};

fn on_disk(git: &FakeGit) -> String {
    match git
        .read_file(Path::new(TARKKA_ROOT), Path::new(PATH))
        .unwrap()
    {
        Version::Text(text) => text,
        version => panic!("expected text, found {version:?}"),
    }
}

#[gpui::test]
async fn typing_saves_a_second_after_it_stops(cx: &mut TestAppContext) {
    let (editor, git, ref mut cx) = editor(cx).await;
    cx.simulate_input("abc");
    assert!(text(&editor, cx).starts_with("abc"));
    cx.advance_clock(AUTO_SAVE_DELAY / 2);
    cx.run_until_parked_with_frame();
    assert!(!on_disk(&git).starts_with("abc"));
    cx.advance_clock(AUTO_SAVE_DELAY);
    cx.run_until_parked_with_frame();
    assert!(on_disk(&git).starts_with("abc"));
}

#[gpui::test]
async fn manual_save_waits_for_the_shortcut(cx: &mut TestAppContext) {
    let (editor, git, ref mut cx) = editor(cx).await;
    cx.update(|_, cx| SAVE.set(SaveMode::Manual, cx));
    cx.simulate_input("x");
    cx.advance_clock(AUTO_SAVE_DELAY * 3);
    cx.run_until_parked_with_frame();
    assert!(!on_disk(&git).starts_with('x'));
    editor.update_in(cx, |editor, window, cx| editor.save(&Save, window, cx));
    cx.run_until_parked_with_frame();
    assert!(on_disk(&git).starts_with('x'));
}
