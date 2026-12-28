//! The pictures of the people a forge names. Each is loaded once an avatar of theirs is drawn, and kept
//! in memory for every other one.

use std::{sync::Arc, time::Duration};

use components::Pictures;
use gpui::{App, AppContext as _, Context, Entity, Global, RenderImage, SharedString, Task};
use indexmap::IndexMap;
use model::PullRequestLists;
use web_time::Instant;

use crate::picture::{let_go, picture};

/// The widest an avatar gets: 20 px at 200% zoom on a display with twice the pixels.
const SIDE: u32 = 80;
/// How many people are kept, which takes up to 13 MB.
const MOST: usize = 512;
/// How many load at once. Whoever is still drawn when one is done gets the next turn, so nobody
/// who was only scrolled past is waited for.
const AT_ONCE: usize = 8;
const TRY_AGAIN: Duration = Duration::from_secs(60);

/// The one loaded first is first.
#[derive(Default)]
struct People(IndexMap<SharedString, Face>);

enum Face {
    Loading(#[expect(dead_code, reason = "dropping it stops it")] Task<()>),
    Loaded(Arc<RenderImage>),
    Failed(Instant),
}

struct GlobalPeople(Entity<People>);

impl Global for GlobalPeople {}

pub(crate) fn init(cx: &mut App) {
    let people = cx.new(|_| People::default());
    cx.set_global(GlobalPeople(people));
    cx.set_global(Pictures(|name, cx| {
        let people = cx.global::<GlobalPeople>().0.clone();
        people.update(cx, |people, cx| people.picture(name, cx))
    }));
}

impl People {
    /// Starts loading the one of `name` unless that was done, and draws again once it's there.
    fn picture(&mut self, name: &SharedString, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let now = cx.background_executor().now();
        match self.0.get(name) {
            Some(Face::Loaded(image)) => return Some(image.clone()),
            Some(Face::Loading(_)) => return None,
            Some(Face::Failed(at)) if now < *at + TRY_AGAIN => return None,
            _ => {}
        }
        let loading = self.0.values().filter(|it| matches!(it, Face::Loading(_)));
        if loading.count() >= AT_ONCE {
            return None;
        }
        let file = PullRequestLists::picture(name, cx)?;
        let image = cx.background_spawn(async move { picture(&file.await?, SIDE) });
        let whose = name.clone();
        let loading = cx.spawn(async move |this, cx| {
            let loaded = image.await;
            this.update(cx, |this, cx| {
                let face = match loaded {
                    Some(picture) => Face::Loaded(picture.image),
                    None => Face::Failed(cx.background_executor().now()),
                };
                this.0.insert(whose, face);
                cx.notify();
            })
            .ok();
        });
        self.0.insert(name.clone(), Face::Loading(loading));
        if self.0.len() > MOST
            && let Some((_, Face::Loaded(image))) = self.0.shift_remove_index(0)
        {
            let_go(image, cx);
        }
        None
    }
}

#[cfg(test)]
mod tests;
