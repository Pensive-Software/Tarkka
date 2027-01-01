use gpui::TestAppContext;
use model::{
    Review as Known, Verdict,
    fixtures::{FakeGit, reading},
};

use super::*;

/// The everyday one with only `reviews` and `remarks`, and the first of its threads, by mira.
fn conversation(
    cx: &mut TestAppContext,
    reviews: &[(&str, Verdict)],
    remarks: Vec<Remark>,
    with: impl FnOnce(&mut PullRequest),
) -> Conversation {
    let mut full = cx.update(|cx| reading::everyday_pull_request(&FakeGit::default(), cx).0);
    let at = full.pull.updated;
    let known = |&(by, verdict): &(&str, Verdict)| Known {
        by: by.to_string().into(),
        verdict,
        at,
    };
    full.pull.reviews = reviews.iter().map(known).collect();
    full.remarks = remarks;
    full.threads.truncate(1);
    with(&mut full);
    Conversation::new(&full, &Reader::default())
}

fn texts<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<String> {
    let entries = entries.into_iter();
    entries
        .map(|entry| entry.written.document.brief().text.text)
        .collect()
}

#[gpui::test]
fn a_reviewer_s_verdict_that_counts_shows_and_not_what_they_said_since(cx: &mut TestAppContext) {
    let (blocks, commented) = (Verdict::ChangesRequested, Verdict::Commented);
    let remarks = vec![
        reading::remark("jonas", Some(blocks), 90, "Not like this."),
        reading::remark("jonas", Some(blocks), 60, "Nor like this."),
        reading::remark("jonas", Some(commented), 5, "Closer."),
    ];
    let it = conversation(cx, &[("jonas", blocks)], remarks, |full| {
        full.threads.clear()
    });
    assert_eq!(
        texts(it.reviews.iter().map(|review| &review.entry)),
        ["Nor like this."]
    );
    assert_eq!(texts(&it.others), ["Not like this.", "Closer."]);
}

#[gpui::test]
fn an_open_line_comment_shows_even_when_its_author_has_no_review(cx: &mut TestAppContext) {
    let shown = |it: Conversation| -> Vec<(String, usize)> {
        let reviews = it.reviews.iter();
        reviews
            .map(|review| (review.entry.author.to_string(), review.line_comments.len()))
            .collect()
    };
    let open = conversation(cx, &[], Vec::new(), |_| {});
    assert_eq!(shown(open), [("mira".to_string(), 1)]);
    let resolved = conversation(cx, &[], Vec::new(), |full| full.threads[0].resolved = true);
    assert_eq!(shown(resolved), []);
}

/// GitHub counts a reply to a line comment as a review.
#[gpui::test]
fn a_review_without_words_shows_only_if_its_author_started_a_line_comment(cx: &mut TestAppContext) {
    let replied = [("jonas", Verdict::Commented), ("mira", Verdict::Commented)];
    let it = conversation(cx, &replied, Vec::new(), |full| {
        full.threads[0].resolved = true
    });
    let authors: Vec<_> = it
        .reviews
        .iter()
        .map(|review| &review.entry.author)
        .collect();
    assert_eq!(authors, ["mira"]);
}

#[gpui::test]
fn what_someone_opened_stays_open_once_there_is_more(cx: &mut TestAppContext) {
    let bot = reading::remark("coverage-bot", None, 90, "Coverage went up.");
    let alone = |full: &mut PullRequest| full.threads.clear();
    let mut was = conversation(cx, &[], vec![bot.clone()], alone);
    was.others[0].state.toggle();
    let approved = Verdict::Approved;
    let remarks = vec![bot, reading::remark("jonas", Some(approved), 5, "Good.")];
    let now = conversation(cx, &[("jonas", approved)], remarks, alone).following(was);
    // They were in view, so the line that comes with the first review doesn't fold them.
    assert!(now.others_open && now.others[0].state.is_open());
}
