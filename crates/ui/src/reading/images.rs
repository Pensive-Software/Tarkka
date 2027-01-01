//! The images on a pull request's page: where each was drawn, and keeping the reader's place when one
//! takes up more room than the box it loaded in.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    mem,
    rc::Rc,
};

use components::{Found, Images, SmoothScroll, draw_again};
use gpui::{App, Bounds, Context, Entity, Pixels, Point, WeakEntity, Window};
use markdown::Image;
use model::ForgeRepository;

use super::ReadingView;
use crate::images::{ImageKey, ImageStore, ImagesFrom, Settled};

pub(super) struct PageImages {
    view: WeakEntity<ReadingView>,
    repository: ForgeRepository,
    pub store: Entity<ImageStore>,
    /// Where the page was painted last, and how far it's scrolled.
    page: Rc<Cell<Option<Bounds<Pixels>>>>,
    scroll: SmoothScroll,
    /// By the image's address in the markdown.
    places: RefCell<HashMap<String, Place>>,
    /// The ones that loaded or failed to, and that the page hasn't made room for. They go on being drawn
    /// as they were.
    settled: RefCell<Vec<String>>,
}

/// Where an image was drawn last, and as what.
struct Place {
    /// From the top of what the page scrolls.
    top: Pixels,
    found: Found,
}

impl PageImages {
    pub fn key(&self, source: &str) -> ImageKey {
        ImageKey {
            from: ImagesFrom::Forge(self.repository.clone()),
            source: source.into(),
        }
    }

    /// Takes the images to make room for now, and whether they're above `top`. Those go first and on
    /// their own, so that everything the page grows by is above it.
    fn take_settled(&self, top: Pixels) -> (Vec<String>, bool) {
        let places = self.places.borrow();
        let is_above = |source: &String| places.get(source).is_some_and(|place| place.top < top);
        let mut settled = self.settled.borrow_mut();
        let (above, others): (Vec<_>, _) = mem::take(&mut *settled).into_iter().partition(is_above);
        if above.is_empty() {
            return (others, false);
        }
        *settled = others;
        (above, true)
    }
}

impl Images for PageImages {
    fn find(&self, image: &Image, cx: &App) -> Found {
        let Some(source) = &image.source else {
            return Found::Failed;
        };
        if self.settled.borrow().contains(source)
            && let Some(place) = self.places.borrow().get(source)
        {
            return place.found.clone();
        }
        self.store.read(cx).find(&self.key(source))
    }

    fn drawn(&self, image: &Image, at: Point<Pixels>, cx: &mut App) {
        let Some(source) = &image.source else {
            return;
        };
        // The list of comments beside the page draws some too.
        let page = self.page.get();
        let page = page.filter(|page| (page.left()..page.right()).contains(&at.x));
        if let Some(page) = page {
            let top = at.y - page.top() - self.scroll.handle().offset().y;
            let found = self.find(image, cx);
            let place = Place { top, found };
            self.places.borrow_mut().insert(source.clone(), place);
        }
        let key = self.key(source);
        self.store.update(cx, |store, cx| store.drawn(key, cx));
    }

    fn clicked(&self, image: &Image, window: &mut Window, cx: &mut App) {
        let Some(source) = &image.source else {
            return;
        };
        let show = |view: &mut ReadingView, cx: &mut Context<ReadingView>| {
            view.show_image(source, window, cx)
        };
        self.view.update(cx, show).ok();
    }
}

impl ReadingView {
    /// Has the page show the images in `repository`'s markdown.
    pub(super) fn show_images(&mut self, repository: &ForgeRepository, cx: &mut Context<Self>) {
        let store = ImageStore::global(cx);
        cx.subscribe(&store, |this, _, Settled(key), cx| {
            let images = this.images.as_ref();
            if let Some(images) = images.filter(|images| images.key(&key.source) == *key) {
                images.settled.borrow_mut().push(key.source.clone());
                cx.notify();
            }
        })
        .detach();
        let images = Rc::new(PageImages {
            view: cx.weak_entity(),
            repository: repository.clone(),
            store,
            page: self.bounds.clone(),
            scroll: self.scroll.clone(),
            places: RefCell::default(),
            settled: RefCell::default(),
        });
        self.comments.reader.images = Some(images.clone());
        self.images = Some(images);
    }

    /// Has everything with an image that just loaded measured again. Keeps what's under an image where it
    /// is on the screen, if the image starts above the screen.
    pub(super) fn follow_images(&mut self, window: &Window) {
        let Some(images) = self.images.clone() else {
            return;
        };
        let (settled, above) = images.take_settled(self.scroll_top());
        for source in &settled {
            if let Some(overview) = self.overview_mut() {
                overview.image_settled(source);
            }
            for comment in self.comments.iter_mut() {
                if comment.written.iter().any(|it| it.shows(source)) {
                    comment.state.rewritten();
                }
            }
        }
        let rows = self.geometry.rows();
        if above && self.held.is_none() && rows == self.lines.rows.len() {
            // The page's end.
            self.held = Some((rows, self.geometry.top(rows)));
            self.measured = None;
        }
        if !images.settled.borrow().is_empty() {
            draw_again(window);
        }
    }
}

#[cfg(test)]
mod tests;
