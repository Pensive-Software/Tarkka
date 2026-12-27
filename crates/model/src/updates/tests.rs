use gpui::{AppContext, TestAppContext};

use super::*;
use crate::{Notices, fixtures::FakeUpdates};

fn checked(backend: &Arc<FakeUpdates>, cx: &mut TestAppContext) -> Entity<Updates> {
    let updates = cx.new(|_| Updates::new(Some(backend.clone())));
    updates.update(cx, |updates, cx| updates.check(cx));
    cx.run_until_parked();
    updates
}

fn status(updates: &Entity<Updates>, cx: &mut TestAppContext) -> Option<UpdateStatus> {
    updates.read_with(cx, |updates, _| Some(updates.found()?.1))
}

fn errors(cx: &mut TestAppContext) -> usize {
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| notices.counts().0)
}

#[gpui::test]
async fn an_update_is_found_then_downloaded_then_installed(cx: &mut TestAppContext) {
    let backend = Arc::new(FakeUpdates::default());
    let updates = checked(&backend, cx);
    assert_eq!(status(&updates, cx), Some(UpdateStatus::Available));

    let downloading = updates.update(cx, |updates, cx| updates.download(cx));
    assert_eq!(status(&updates, cx), Some(UpdateStatus::Downloading(0.)));
    downloading.await.unwrap();
    assert_eq!(status(&updates, cx), Some(UpdateStatus::Downloaded));

    let installing = updates.update(cx, |updates, cx| updates.install_on_exit(cx));
    installing.await.unwrap();
    assert_eq!(backend.installs().as_deref(), Some(FakeUpdates::VERSION));
}

#[gpui::test]
async fn a_download_goes_on_when_nobody_waits_for_it(cx: &mut TestAppContext) {
    let updates = checked(&Arc::default(), cx);
    drop(updates.update(cx, |updates, cx| updates.download(cx)));
    cx.run_until_parked();
    assert_eq!(status(&updates, cx), Some(UpdateStatus::Downloaded));
}

#[gpui::test]
async fn a_download_that_fails_can_be_tried_again(cx: &mut TestAppContext) {
    let backend = Arc::new(FakeUpdates::default());
    let updates = checked(&backend, cx);
    backend.go_offline(true);
    let downloading = updates.update(cx, |updates, cx| updates.download(cx));
    downloading.await.unwrap_err();
    assert_eq!(status(&updates, cx), Some(UpdateStatus::Available));

    backend.go_offline(false);
    let downloading = updates.update(cx, |updates, cx| updates.download(cx));
    downloading.await.unwrap();
    assert_eq!(status(&updates, cx), Some(UpdateStatus::Downloaded));
}

#[gpui::test]
fn a_check_keeps_what_it_found_when_the_next_one_fails(cx: &mut TestAppContext) {
    let backend = Arc::new(FakeUpdates::default());
    let updates = checked(&backend, cx);
    backend.go_offline(true);
    for _ in 0..2 {
        updates.update(cx, |updates, cx| updates.check(cx));
        cx.run_until_parked();
    }
    assert_eq!(status(&updates, cx), Some(UpdateStatus::Available));
    assert_eq!(errors(cx), 1, "each failure took the last one's place");
}

#[gpui::test]
fn a_release_taken_back_is_no_longer_offered(cx: &mut TestAppContext) {
    let backend = Arc::new(FakeUpdates::default());
    let updates = checked(&backend, cx);
    backend.publish(Vec::new());
    updates.update(cx, |updates, cx| updates.check(cx));
    cx.run_until_parked();
    assert_eq!(status(&updates, cx), None);
}

#[gpui::test]
fn a_newer_release_waits_while_one_is_downloaded(cx: &mut TestAppContext) {
    let backend = Arc::new(FakeUpdates::default());
    let updates = checked(&backend, cx);
    drop(updates.update(cx, |updates, cx| updates.download(cx)));
    cx.run_until_parked();
    backend.publish(vec![Release {
        version: "9.0.0".into(),
        notes: String::new(),
    }]);
    updates.update(cx, |updates, cx| updates.check(cx));
    cx.run_until_parked();
    updates.read_with(cx, |updates, _| {
        let (update, status) = updates.found().unwrap();
        assert_eq!(update.version, FakeUpdates::VERSION);
        assert_eq!(status, UpdateStatus::Downloaded);
    });
}
