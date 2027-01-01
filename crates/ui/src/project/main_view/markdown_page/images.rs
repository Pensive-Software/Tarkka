//! The images in a Markdown file: those in its worktree, and the web's, which only the forge is
//! asked for.

use std::{cell::RefCell, path::PathBuf};

use components::{Found, Images};
use gpui::{App, Context, Entity, Pixels, Point, Window};
use markdown::Image;
use model::{Document, ForgeRepository};

use super::{
    MarkdownPage,
    links::{self, Target},
};
use crate::{
    images::{ImageKey, ImageStore, ImagesFrom, Settled},
    project::shown_worktree::ShownWorktree,
};

pub(super) struct FileImages {
    store: Entity<ImageStore>,
    worktree: ImagesFrom,
    /// Where the Markdown file is in it.
    file: PathBuf,
    /// `None` until it's found.
    pub forge: RefCell<Option<ForgeRepository>>,
}

impl FileImages {
    pub fn new(
        worktree: &ShownWorktree,
        document: &Entity<Document>,
        cx: &mut Context<MarkdownPage>,
    ) -> Self {
        let store = ImageStore::global(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&store, |page, _, Settled(_), _| page.image_settled = true)
            .detach();
        Self {
            store,
            worktree: ImagesFrom::Worktree(worktree.projects.downgrade(), worktree.path.clone()),
            file: document.read(cx).key().path.clone(),
            forge: RefCell::default(),
        }
    }

    fn key(&self, image: &Image) -> Option<ImageKey> {
        let address = image.source.as_ref()?;
        let (from, source) = match links::target(&self.file, address) {
            Target::Page => {
                let forge = self.forge.borrow().clone()?;
                (ImagesFrom::Forge(forge), address.clone())
            }
            Target::File(path) => (self.worktree.clone(), path.to_str()?.to_owned()),
            Target::Heading(_) => return None,
        };
        Some(ImageKey { from, source })
    }

    pub fn is_on_the_web(&self, image: &Image) -> bool {
        let address = image.source.as_deref();
        address.is_some_and(|it| links::target(&self.file, it) == Target::Page)
    }
}

impl Images for FileImages {
    fn find(&self, image: &Image, cx: &App) -> Found {
        let key = self.key(image);
        key.map_or(Found::Failed, |key| self.store.read(cx).find(&key))
    }

    fn drawn(&self, image: &Image, _: Point<Pixels>, cx: &mut App) {
        if let Some(key) = self.key(image) {
            self.store.update(cx, |store, cx| store.drawn(key, cx));
        }
    }

    // A file's images have nowhere to go unless they're in a link.
    fn clicked(&self, _: &Image, _: &mut Window, _: &mut App) {}
}
