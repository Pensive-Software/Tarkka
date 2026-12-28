//! The comments and reviews that quitting would lose, on every page whether it's open or not, and
//! the prompt they'd be copied as.

use gpui::{App, BorrowAppContext as _, Context, Entity, Global, WeakEntity};
use model::{CommentsOn, Projects, PullRequestLists, Source, UnsentComment, UnsentPage};

use super::{
    ReadingView, Subject,
    prompt::{Asked, prompt},
};

/// The pages that keep their comments when they close.
#[derive(Default)]
struct OpenPages(Vec<WeakEntity<ReadingView>>);

impl Global for OpenPages {}

pub(super) fn opened(cx: &mut Context<ReadingView>) {
    let page = cx.weak_entity();
    cx.default_global::<OpenPages>();
    cx.update_global(|pages: &mut OpenPages, _| {
        pages.0.retain(|page| page.upgrade().is_some());
        pages.0.push(page);
    });
}

fn open_pages(cx: &App) -> Vec<Entity<ReadingView>> {
    let pages = cx.try_global::<OpenPages>();
    let pages = pages.into_iter().flat_map(|pages| &pages.0);
    pages.filter_map(WeakEntity::upgrade).collect()
}

/// Each page's once. Pull requests come first and uncommitted changes last.
pub(crate) fn all_unsent(projects: &Entity<Projects>, cx: &App) -> Vec<UnsentPage> {
    let kept = projects.read(cx).kept_unsent().iter().cloned();
    let open = open_pages(cx).into_iter();
    let open = open.filter_map(|page| page.read(cx).unsent_page(cx));
    let unsent: Vec<_> = open.chain(kept).collect();
    let reviews = PullRequestLists::opened(cx).iter().map(|forge| {
        let forge = forge.read(cx);
        let here = unsent.iter().filter(|page| page.on == forge.comments_on());
        let changes = here.flat_map(|page| &page.comments);
        forge.unsaved(changes.filter_map(|comment| comment.changes).collect())
    });
    let mut pages: Vec<UnsentPage> = Vec::new();
    for page in reviews.chain(unsent.iter().cloned()) {
        match pages.iter_mut().find(|other| other.on == page.on) {
            Some(other) => other.comments.extend(page.comments),
            None => pages.push(page),
        }
    }
    pages.retain(|page| page.summary.is_some() || !page.comments.is_empty());
    pages.sort_by_key(|page| match &page.on {
        CommentsOn::PullRequest { .. } => 0,
        CommentsOn::Changes { source, .. } => match source {
            Source::Uncommitted => 2,
            _ => 1,
        },
    });
    pages
}

/// Says which repository each page is in when there are several.
pub(crate) fn prompt_for(pages: &[UnsentPage]) -> String {
    let prompts = pages.iter().map(|page| {
        let asked: Vec<_> = page.comments.iter().map(Asked::of).collect();
        let summary = page.summary.as_ref().map(|summary| &*summary.text);
        let prompt = prompt(&subject(page), false, summary, &asked);
        let place = match &page.on {
            CommentsOn::PullRequest { repository, .. } => repository.path.clone(),
            CommentsOn::Changes { worktree, .. } => worktree.display().to_string(),
        };
        match pages.len() {
            1 => prompt,
            _ => format!("In {place}:\n\n{prompt}"),
        }
    });
    prompts.collect::<Vec<_>>().join("\n\n---\n\n")
}

fn subject(page: &UnsentPage) -> Subject {
    let title = page.title.clone();
    match &page.on {
        CommentsOn::PullRequest { number, .. } => Subject::PullRequest {
            number: *number,
            title,
            source: None,
        },
        CommentsOn::Changes { source, .. } => match source.commit() {
            Some(sha) => Subject::Commit {
                sha: sha.to_string(),
                title,
            },
            None => Subject::Uncommitted,
        },
    }
}

/// The file `comment` is on and its lines, such as "hold.rs:8-10".
pub(crate) fn commented_place(comment: &UnsentComment) -> String {
    let name = comment.thread.path.file_name().unwrap_or_default();
    let name = name.to_string_lossy();
    match Asked::of(comment).lines {
        Some(lines) => format!("{name}:{lines}"),
        None => name.into_owned(),
    }
}
