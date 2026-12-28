//! Loads the profile pictures that avatars show. A person's picture loads the first time an avatar of
//! that person is drawn, and stays in memory for that person's other avatars.

use std::{sync::Arc, time::Duration};

use components::Pictures;
use gpui::{App, AppContext as _, Context, Entity, Global, RenderImage, SharedString, Task};
use indexmap::IndexMap;
use model::PullRequestLists;
use web_time::Instant;

use crate::picture::{let_go, picture};

/// How many pixels wide the widest avatar is: 20 px at 200% zoom, on a display with twice the pixels.
const WIDEST_AVATAR: u32 = 80;
/// How many people's pictures stay in memory. That many pictures take up to 13 MB.
const MOST_KEPT: usize = 512;
/// How many pictures load at the same time. When one has loaded, the window is drawn again, and the
/// avatars in the window that still have no picture ask for theirs. There's no queue, so pictures of
/// people who were scrolled out of view aren't loaded.
const LOADING_AT_ONCE: usize = 8;
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(60);

/// Each person's picture, in the order the pictures were asked for. The first one is dropped when there
/// are more than `MOST_KEPT`.
#[derive(Default)]
struct People(IndexMap<SharedString, Face>);

enum Face {
    Loading(#[expect(dead_code, reason = "dropping the task stops the loading")] Task<()>),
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
    /// The picture of `name`, if the picture has loaded. If nothing has asked for the picture yet, this
    /// starts loading it, and has the window drawn again once the picture has loaded. A picture that
    /// failed to load is tried again after `TRY_AGAIN_AFTER`.
    fn picture(&mut self, name: &SharedString, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let now = cx.background_executor().now();
        match self.0.get(name) {
            Some(Face::Loaded(image)) => return Some(image.clone()),
            Some(Face::Loading(_)) => return None,
            Some(Face::Failed(at)) if now < *at + TRY_AGAIN_AFTER => return None,
            _ => {}
        }
        let loading = self.0.values().filter(|it| matches!(it, Face::Loading(_)));
        if loading.count() >= LOADING_AT_ONCE {
            return None;
        }
        let file = PullRequestLists::picture(name, cx)?;
        let image = cx.background_spawn(async move { picture(&file.await?, WIDEST_AVATAR) });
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
        if self.0.len() > MOST_KEPT
            && let Some((_, Face::Loaded(image))) = self.0.shift_remove_index(0)
        {
            let_go(image, cx);
        }
        None
    }
}

#[cfg(test)]
mod tests;
