//! Loads the images of markdown, and keeps the ones that were on the screen last.

use std::{collections::HashMap, mem, path::PathBuf, sync::Arc, time::Duration};

use components::{Found, Picture, file_size};
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Global, RenderImage, Task, WeakEntity,
};
use model::{ForgeRepository, Projects, PullRequestLists, SvgDrawer};
use web_time::Instant;

use crate::{
    change_after,
    picture::{format_name, is_svg, let_go, picture, svg_picture, thumbnail},
    slow_load::SLOW,
};

/// How many pixels an image keeps on its longest side: as many as the widest text takes up at 200% zoom,
/// on a display with twice the pixels.
const LONGEST: u32 = 3040;
/// How many bytes of pixels stay in memory, which is about 40 screenshots.
const MOST_KEPT: usize = 200 * 1024 * 1024;
/// When one has loaded, the page is drawn again and the images on it that still wait ask again. So ones
/// that were scrolled past meanwhile aren't loaded.
const LOADING_AT_ONCE: usize = 4;
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(60);
/// Images drawn this close together are on the screen together.
const TOGETHER: Duration = Duration::from_secs(1);

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct ImageKey {
    pub from: ImagesFrom,
    /// Its address in the markdown, or its path in the worktree.
    pub source: String,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum ImagesFrom {
    /// What people write in a repository, whose images only the forge is asked for.
    Forge(ForgeRepository),
    /// The files in a worktree.
    Worktree(WeakEntity<Projects>, PathBuf),
}

impl ImageKey {
    /// `None` where there's nothing to read it from.
    fn read(&self, cx: &App) -> Option<Task<Option<Vec<u8>>>> {
        match &self.from {
            ImagesFrom::Forge(repository) => PullRequestLists::image(repository, &self.source, cx),
            ImagesFrom::Worktree(projects, worktree) => {
                let projects = projects.upgrade()?;
                Some(
                    projects
                        .read(cx)
                        .read_image(worktree, self.source.as_ref(), cx),
                )
            }
        }
    }
}

/// An image loaded or failed to, which can change how tall it's drawn.
pub(crate) struct Settled(pub ImageKey);

#[derive(Default)]
pub(crate) struct ImageStore(HashMap<ImageKey, Kept>);

struct Kept {
    state: State,
    /// Stays known once the image is let go of, so nothing moves when it loads again.
    size: Option<(u32, u32)>,
    /// What its file is like, such as "251.4 KB, PNG", once that arrived.
    file: Option<String>,
    /// Stays too, since a page of them takes less than one picture does.
    thumbnail: Option<Arc<RenderImage>>,
    /// When it was on the screen last, unless that was only ever as a thumbnail.
    drawn: Option<Instant>,
}

/// What a file turned out to hold.
struct Read {
    picture: Picture,
    thumbnail: Arc<RenderImage>,
    file: String,
}

enum State {
    Waiting,
    Loading {
        slow: bool,
        /// Whether it failed before. Then it goes on being shown as failed, rather than as large as it is
        /// for as long as it loads.
        again: bool,
        _load: Task<()>,
        _slow: Task<()>,
    },
    Loaded {
        picture: Picture,
        spun_until: Option<Instant>,
    },
    /// When to try again. `None` for a file that arrived but can't be shown.
    Failed(Option<Instant>),
}

struct GlobalImages(Entity<ImageStore>);

impl Global for GlobalImages {}

impl EventEmitter<Settled> for ImageStore {}

impl ImageStore {
    /// The app's, made on first use.
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(images) = cx.try_global::<GlobalImages>() {
            return images.0.clone();
        }
        let images = cx.new(|_| Self::default());
        cx.set_global(GlobalImages(images.clone()));
        images
    }

    pub fn find(&self, key: &ImageKey) -> Found {
        let Some(kept) = self.0.get(key) else {
            return Found::Waiting {
                slow: false,
                size: None,
            };
        };
        match &kept.state {
            State::Waiting => Found::Waiting {
                slow: false,
                size: kept.size,
            },
            State::Loading { again: true, .. } | State::Failed(_) => Found::Failed,
            State::Loading { slow, .. } => Found::Waiting {
                slow: *slow,
                size: kept.size,
            },
            State::Loaded {
                picture,
                spun_until,
            } => Found::Loaded {
                picture: picture.clone(),
                spun_until: *spun_until,
            },
        }
    }

    /// How many pixels wide and tall it is, if it ever loaded.
    pub fn size(&self, key: &ImageKey) -> Option<(u32, u32)> {
        self.0.get(key)?.size
    }

    /// How large it is and what its file is like, such as "1440 × 900, 251.4 KB, PNG".
    pub fn facts(&self, key: &ImageKey) -> Option<String> {
        let kept = self.0.get(key)?;
        let (width, height) = kept.size?;
        Some(format!("{width} × {height}, {}", kept.file.as_ref()?))
    }

    pub fn thumbnail(&self, key: &ImageKey) -> Option<Arc<RenderImage>> {
        self.0.get(key)?.thumbnail.clone()
    }

    /// Call it each time the image is drawn. Loads it unless it's here, on its way or failed just now.
    pub fn drawn(&mut self, key: ImageKey, cx: &mut Context<Self>) {
        self.load(key.clone(), cx);
        if let Some(kept) = self.0.get_mut(&key) {
            kept.drawn = Some(cx.background_executor().now());
        }
    }

    /// The same for its thumbnail, which needs no picture once it's there.
    pub fn drawn_small(&mut self, key: ImageKey, cx: &mut Context<Self>) {
        if self.thumbnail(&key).is_none() {
            self.load(key, cx);
        }
    }

    fn load(&mut self, key: ImageKey, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let states = self.0.values().map(|kept| &kept.state);
        let loading = states.filter(|state| matches!(state, State::Loading { .. }));
        let is_busy = loading.count() >= LOADING_AT_ONCE;
        let kept = self.0.entry(key.clone()).or_insert(Kept {
            state: State::Waiting,
            size: None,
            file: None,
            thumbnail: None,
            drawn: None,
        });
        match kept.state {
            State::Loading { .. } | State::Loaded { .. } => return,
            State::Failed(again_at) if again_at.is_none_or(|at| now < at) => return,
            State::Waiting | State::Failed(_) => {}
        }
        if is_busy {
            return;
        }
        let Some(file) = key.read(cx) else {
            return;
        };
        let svgs = cx.try_global::<SvgDrawer>().copied();
        let image = cx.background_spawn(async move {
            let again_at = Some(now + TRY_AGAIN_AFTER);
            let file = file.await.ok_or(again_at)?;
            let picture = match svgs {
                // A large one can take too long only because the computer is busy.
                Some(SvgDrawer(draw)) if is_svg(&file) => {
                    draw(&file, LONGEST).and_then(svg_picture).ok_or(again_at)?
                }
                _ => picture(&file, LONGEST).ok_or(None)?,
            };
            Ok(Read {
                thumbnail: thumbnail(&picture),
                file: format!("{}, {}", file_size(file.len()), format_name(&file)),
                picture,
            })
        });
        let whose = key.clone();
        let load = cx.spawn(async move |this, cx| {
            let loaded = image.await;
            this.update(cx, |this, cx| this.settle(whose, loaded, cx))
                .ok();
        });
        kept.state = State::Loading {
            slow: false,
            again: matches!(kept.state, State::Failed(_)),
            _load: load,
            _slow: change_after(
                SLOW,
                move |this: &mut Self| {
                    let kept = this.0.get_mut(&key);
                    if let Some(State::Loading { slow, .. }) = kept.map(|kept| &mut kept.state) {
                        *slow = true;
                    }
                },
                cx,
            ),
        };
    }

    /// `loaded` is when to try again for one that failed.
    fn settle(
        &mut self,
        key: ImageKey,
        loaded: Result<Read, Option<Instant>>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let spun = matches!(self.find(&key), Found::Waiting { slow: true, .. });
        let Some(kept) = self.0.get_mut(&key) else {
            return;
        };
        kept.state = match loaded {
            Ok(Read {
                picture,
                thumbnail,
                file,
            }) => {
                kept.size = Some((picture.width, picture.height));
                kept.file = Some(file);
                kept.thumbnail.get_or_insert(thumbnail);
                State::Loaded {
                    picture,
                    spun_until: spun.then_some(now),
                }
            }
            Err(again_at) => State::Failed(again_at),
        };
        self.make_room(cx);
        cx.emit(Settled(key));
        cx.notify();
    }

    /// Lets go of the images that went off the screen first, until the others fit.
    fn make_room(&mut self, cx: &mut App) {
        let last = self.0.values().filter_map(|kept| kept.drawn).max();
        while self.0.values().map(Kept::bytes).sum::<usize>() > MOST_KEPT {
            let loaded = self.0.values_mut().filter(|kept| kept.bytes() > 0);
            let Some(oldest) = loaded.min_by_key(|kept| kept.drawn) else {
                return;
            };
            let is_shown = |drawn| Some(drawn + TOGETHER) >= last;
            if oldest.drawn.is_some_and(is_shown) {
                return;
            }
            let was = mem::replace(&mut oldest.state, State::Waiting);
            if let State::Loaded { picture, .. } = was {
                let_go(picture.image, cx);
            }
        }
    }
}

#[cfg(test)]
impl ImageStore {
    pub fn sources(&self) -> Vec<String> {
        self.0.keys().map(|key| key.source.clone()).collect()
    }

    /// Whether it was ever on the screen as more than a thumbnail.
    pub fn was_drawn(&self, key: &ImageKey) -> bool {
        self.0.get(key).is_some_and(|kept| kept.drawn.is_some())
    }
}

impl Kept {
    /// How many its pixels take up, which is none unless it's loaded.
    fn bytes(&self) -> usize {
        match &self.state {
            State::Loaded { picture, .. } => picture.image.as_bytes(0).map_or(0, <[u8]>::len),
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests;
