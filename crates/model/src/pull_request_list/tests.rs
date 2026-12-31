use gpui::TestAppContext;

use super::*;
use crate::{
    Merge, PullRequestSummary, StateChange, WriteProblem,
    fixtures::{FakeForge, as_of, pull_requests::busy},
};

const REMOTE: &str = "github.com/ferry/ferry";

fn list_of(
    remote: &str,
    forge: &Arc<FakeForge>,
    cx: &mut TestAppContext,
) -> Entity<PullRequestList> {
    let mut lists = PullRequestLists::new(Some(forge.clone()));
    let list = cx.update(|cx| lists.of(&[remote.into()], cx));
    list.expect("there's a forge")
}

fn read(list: &Entity<PullRequestList>, now: SystemTime, cx: &mut TestAppContext) {
    list.update(cx, |list, cx| list.read(now, cx));
    cx.run_until_parked();
}

/// Reads the list and calls `then` once its first part is in.
fn read_with_first_part(
    list: &Entity<PullRequestList>,
    then: impl FnOnce(&PullRequestList) + 'static,
    cx: &mut TestAppContext,
) {
    let mut then = Some(then);
    let watching = cx.update(|cx| {
        cx.observe(list, move |list, cx| {
            let list = list.read(cx);
            if list.progress().is_some()
                && let Some(then) = then.take()
            {
                then(list);
            }
        })
    });
    read(list, as_of(), cx);
    drop(watching);
}

fn open(list: &Entity<PullRequestList>, cx: &mut TestAppContext) -> Vec<PullRequestSummary> {
    list.read_with(cx, |list, _| list.pulls().unwrap().open.clone())
}

#[gpui::test]
fn a_lost_connection_keeps_what_was_read_and_reading_goes_on_from_there(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of(REMOTE, &forge, cx);
    let losing = forge.clone();
    let lose = move |_: &PullRequestList| losing.fail(Some(ForgeProblem::Offline));
    read_with_first_part(&list, lose, cx);
    let some = open(&list, cx);
    list.read_with(cx, |list, _| {
        assert_eq!(list.unread(), Some(&Unread::Problem(ForgeProblem::Offline)));
        assert!(!list.is_reading() && list.read_at().is_none());
        assert!(some.len() < list.total());
    });

    forge.fail(None);
    list.update(cx, |list, cx| {
        list.read(as_of(), cx);
        assert_eq!(list.progress(), Some(some.len()), "it starts over");
    });
    cx.run_until_parked();
    assert_eq!(open(&list, cx), busy().open);
    list.read_with(cx, |list, _| assert_eq!(list.unread(), None));
}

#[gpui::test]
fn one_updated_while_the_rest_are_read_is_not_missed(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of(REMOTE, &forge, cx);
    let mut later = busy();
    let mut moved: Vec<_> = later.open.drain(100..130).collect();
    for pull in &mut moved {
        pull.updated = as_of();
    }
    later.open.splice(0..0, moved);
    let serving = (forge.clone(), later.clone());
    read_with_first_part(&list, move |_| serving.0.serve(serving.1), cx);
    // More moved than fit in one part.
    assert_eq!(open(&list, cx), later.open);
}

#[gpui::test]
fn one_that_changes_after_its_part_was_read_is_not_missed(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let lists = cx.new(|_| PullRequestLists::new(Some(forge.clone())));
    let list = lists.update(cx, |lists, cx| lists.of(&[REMOTE.into()], cx));
    let list = list.unwrap();
    read(&list, as_of(), cx);
    let first = open(&list, cx).remove(0);
    let repository = list.read_with(cx, |list, _| list.repository().unwrap().clone());
    let opened = lists.update(cx, |lists, cx| lists.open(repository, first.clone(), cx));
    let opened = opened.unwrap();

    let mut close = Some(move |cx: &mut App| {
        forge.change_state(&first.id, StateChange::Close).unwrap();
        opened.update(cx, |_, cx| cx.emit(StateChanged));
    });
    let watching = cx.update(|cx| {
        cx.observe(&list, move |list, cx| {
            if list.read(cx).progress().is_some()
                && let Some(close) = close.take()
            {
                close(cx);
            }
        })
    });
    read(&list, as_of(), cx);
    drop(watching);
    assert_eq!(open(&list, cx), busy().open[1..]);
}

#[gpui::test]
fn reading_again_keeps_the_list_whole_and_drops_the_closed_ones_at_its_end(
    cx: &mut TestAppContext,
) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of(REMOTE, &forge, cx);
    read(&list, as_of(), cx);
    let mut later = busy();
    later.open.retain(|pull| pull.number % 2 == 0);
    forge.serve(later.clone());
    let whole = busy().open.len();
    let kept = move |list: &PullRequestList| assert_eq!(list.pulls().unwrap().open.len(), whole);
    read_with_first_part(&list, kept, cx);
    assert_eq!(open(&list, cx), later.open);
}

#[gpui::test]
fn coming_back_reads_the_list_again_once_it_is_old(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of(REMOTE, &forge, cx);
    let come_back = |after: u64, cx: &mut TestAppContext| {
        let now = as_of() + Duration::from_secs(after);
        list.update(cx, |list, cx| list.read_if_old(now, cx));
        cx.run_until_parked();
        list.read_with(cx, |list, _| list.read_at())
    };
    assert_eq!(come_back(0, cx), Some(as_of()));
    assert_eq!(come_back(60, cx), Some(as_of()), "it took many parts");
    let hour = Duration::from_secs(60 * 60);
    assert_eq!(come_back(60 * 60, cx), Some(as_of() + hour));
}

#[gpui::test]
fn a_repository_elsewhere_has_no_list(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of("git.example.com/ferry/ferry", &forge, cx);
    read(&list, as_of(), cx);
    list.read_with(cx, |list, _| {
        assert_eq!(list.unread(), Some(&Unread::NotOnForge));
        assert!(list.pulls().is_none() && !list.is_reading());
    });
}

#[gpui::test]
fn coming_back_waits_out_a_rate_limit(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of(REMOTE, &forge, cx);
    let until = as_of() + Duration::from_secs(60);
    forge.fail(Some(ForgeProblem::RateLimited { until, me: None }));
    read(&list, as_of(), cx);
    forge.fail(None);
    let come_back = |now: SystemTime, cx: &mut TestAppContext| {
        list.update(cx, |list, cx| list.read_if_old(now, cx));
        cx.run_until_parked();
        list.read_with(cx, |list, _| list.is_whole())
    };
    assert!(!come_back(until - Duration::from_secs(1), cx));
    assert!(come_back(until, cx));
}

#[gpui::test]
fn coming_back_leaves_why_it_failed_until_the_forge_answers(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of(REMOTE, &forge, cx);
    forge.fail(Some(ForgeProblem::Offline));
    read(&list, as_of(), cx);
    forge.fail(None);
    list.update(cx, |list, cx| {
        list.read_if_old(as_of(), cx);
        assert!(list.unread().is_some() && !list.is_reading());
    });
    cx.run_until_parked();
    list.read_with(cx, |list, _| {
        assert!(list.unread().is_none() && list.is_whole());
    });
}

#[gpui::test]
fn trying_again_takes_why_it_failed_away_even_while_it_is_read(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of(REMOTE, &forge, cx);
    forge.fail(Some(ForgeProblem::Offline));
    read(&list, as_of(), cx);
    list.update(cx, |list, cx| {
        list.read_if_old(as_of(), cx);
        list.read(as_of(), cx);
        assert!(list.unread().is_none() && list.is_reading());
    });
}

#[gpui::test]
fn a_host_is_named_once_and_a_folder_not_at_all(cx: &mut TestAppContext) {
    let remotes = [
        "https://gitlab.com/ferry/ferry.git",
        "git@gitlab.com:vera/ferry.git",
        "ssh://git@git.example.com:2222/ferry/ferry",
        "/srv/git/ferry.git",
        "../ferry",
        r"C:\srv\ferry",
        "D:/srv/ferry",
    ];
    let remotes = remotes.map(crate::remote_key);
    let mut lists = PullRequestLists::new(Some(Arc::new(FakeForge::default())));
    let list = cx.update(|cx| lists.of(&remotes, cx)).unwrap();
    list.read_with(cx, |list, _| {
        assert_eq!(list.hosts(), ["git.example.com", "gitlab.com"]);
    });
}

/// Merges pull requests of one repository.
struct Merging {
    forge: Arc<FakeForge>,
    lists: Entity<PullRequestLists>,
    repository: ForgeRepository,
}

impl Merging {
    fn new(cx: &mut TestAppContext) -> Self {
        let forge = Arc::new(FakeForge::default());
        let lists = cx.new(|_| PullRequestLists::new(Some(forge.clone())));
        cx.update(|cx| PullRequestLists::set_global(lists.clone(), cx));
        let repository = forge.find(&[REMOTE.into()]).unwrap().unwrap();
        Self {
            forge,
            lists,
            repository,
        }
    }

    /// Asks to merge `pull` by each of `methods`, one right after the other.
    fn merge(&self, pull: PullRequestSummary, methods: &[MergeMethod], cx: &mut TestAppContext) {
        let full = self.forge.pull_request(&self.repository, pull.number);
        let plan = full.unwrap().merge_plan(pull.head_commit.clone());
        let repository = self.repository.clone();
        let open = self
            .lists
            .update(cx, |lists, cx| lists.open(repository, pull, cx));
        open.unwrap().update(cx, |pull, cx| {
            for &method in methods {
                let way = Merge {
                    method,
                    title: String::new(),
                    body: String::new(),
                };
                pull.merge(plan.clone(), way, cx);
            }
        });
        cx.run_until_parked();
    }

    fn last_method(&self, cx: &mut TestAppContext) -> Option<MergeMethod> {
        cx.update(|cx| PullRequestLists::last_method(&self.repository, cx))
    }
}

#[gpui::test]
fn how_you_merged_is_remembered_for_that_repository_alone(cx: &mut TestAppContext) {
    let merging = Merging::new(cx);
    merging.merge(busy().open.remove(0), &[MergeMethod::Rebase], cx);
    assert_eq!(merging.last_method(cx), Some(MergeMethod::Rebase));
    let elsewhere = merging.forge.find(&["github.com/ferry/harbor".into()]);
    let elsewhere = elsewhere.unwrap().unwrap();
    let last = cx.update(|cx| PullRequestLists::last_method(&elsewhere, cx));
    assert_eq!(last, None);
}

#[gpui::test]
fn only_a_way_it_s_known_to_have_merged_is_remembered(cx: &mut TestAppContext) {
    let merging = Merging::new(cx);
    let mut pulls = busy().open.into_iter();
    let (closed, lost, joined) = (pulls.next(), pulls.next(), pulls.next());
    let squash = [MergeMethod::Squash];

    let closed = closed.unwrap();
    let close = StateChange::Close;
    merging.forge.change_state(&closed.id, close).unwrap();
    merging.merge(closed, &squash, cx);
    // It merged, but an earlier time it was asked for may have been what did it.
    merging.forge.fail_writes(Some(WriteProblem::Unanswered));
    merging.merge(lost.unwrap(), &squash, cx);
    assert_eq!(merging.last_method(cx), None);

    merging.forge.fail_writes(None);
    merging.forge.start_merging(MergeMethod::Rebase);
    merging.merge(joined.unwrap(), &squash, cx);
    assert_eq!(merging.last_method(cx), Some(MergeMethod::Rebase));
}

#[gpui::test]
fn one_that_s_merging_isn_t_merged_again_some_other_way(cx: &mut TestAppContext) {
    let merging = Merging::new(cx);
    let both = [MergeMethod::Squash, MergeMethod::Rebase];
    merging.merge(busy().open.remove(0), &both, cx);
    assert_eq!(merging.last_method(cx), Some(MergeMethod::Squash));
}

#[gpui::test]
async fn what_a_commit_came_with_is_kept_and_a_failure_is_not(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let list = list_of(REMOTE, &forge, cx);
    let pull = busy().open.remove(0);
    let commit = SharedString::from(pull.head_commit);
    let came_with = |cx: &mut TestAppContext| {
        let asked = list.update(cx, |list, cx| list.came_with(commit.clone(), cx));
        async move { asked.await.map(|pull| pull.number) }
    };
    forge.fail(Some(ForgeProblem::Offline));
    assert_eq!(came_with(cx).await, None);
    forge.fail(None);
    assert_eq!(came_with(cx).await, Some(pull.number));
    forge.fail(Some(ForgeProblem::Offline));
    assert_eq!(came_with(cx).await, Some(pull.number));
}
