//! Every image of a pull request, one at a time over its page: the description's, then those of what was
//! said about it, then those of the comments on its code.

use std::{iter, rc::Rc, time::SystemTime};

use components::{ImageViewer, ViewerKeys, image_name, is_badge};
use gpui::{AnyElement, App, Context, ScrollHandle, SharedString, Window, actions};
use markdown::Image;

use super::ReadingView;
use crate::{
    age::ago,
    images::{ImageKey, ImageStore},
    key_binding,
    popover::{self, ClosePopover, Popover, PopoverHost},
    shortcut::shortcut,
    view_callback_with,
};

actions!(image_gallery, [PreviousImage, NextImage]);

pub(super) fn bind_keys(cx: &mut App) {
    let gallery = Some("Reading > Menu");
    cx.bind_keys([
        key_binding("left", PreviousImage, gallery, cx),
        key_binding("right", NextImage, gallery, cx),
    ]);
}

/// The image that shows.
pub(super) struct Shown {
    source: String,
    /// How far the small ones under it are scrolled.
    scroll: ScrollHandle,
}

struct Listed<'a> {
    image: &'a Image,
    key: ImageKey,
    from: From,
}

#[derive(Clone)]
enum From {
    Description,
    /// A comment that isn't sent.
    You,
    Comment {
        by: SharedString,
        at: SystemTime,
    },
}

impl PopoverHost<Shown> for ReadingView {
    const STAYS_BEHIND: bool = true;

    fn popover(&mut self) -> &mut Popover<Shown> {
        &mut self.gallery
    }
}

impl ReadingView {
    pub(super) fn show_image(&mut self, source: &str, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.gallery.key();
        let scroll = shown.map_or_else(ScrollHandle::new, |shown| shown.scroll.clone());
        let listed = self.listed_images(source, cx);
        if let Some(at) = place_of(source, &listed) {
            scroll.scroll_to_item(at);
        }
        let source = source.into();
        self.open_popover(Shown { source, scroll }, window, cx);
    }

    pub(super) fn previous_image(
        &mut self,
        _: &PreviousImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_image(|at, count| (at + count - 1) % count, window, cx);
    }

    pub(super) fn next_image(
        &mut self,
        _: &NextImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_image(|at, count| (at + 1) % count, window, cx);
    }

    fn step_image(
        &mut self,
        step: fn(usize, usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self.gallery.key() else {
            return cx.propagate();
        };
        let listed = self.listed_images(&shown.source, cx);
        let Some(at) = place_of(&shown.source, &listed) else {
            return;
        };
        let source = listed[step(at, listed.len())].key.source.clone();
        self.show_image(&source, window, cx);
    }

    /// Closes it when its image is gone. That takes the focus along, which nothing notices while another
    /// window has it.
    pub(super) fn follow_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Shown { source, .. }) = self.gallery.key()
            && place_of(source, &self.listed_images(source, cx)).is_none()
        {
            PopoverHost::<Shown>::close_popover(self, window, cx);
        }
    }

    /// Each image once, without the badges. Keeps the one at `shown`, which may turn out to be a badge only
    /// once it loads.
    fn listed_images(&self, shown: &str, cx: &App) -> Vec<Listed<'_>> {
        let (Some(images), Some(overview)) = (&self.images, self.overview()) else {
            return Vec::new();
        };
        let description = iter::once((&overview.description, From::Description));
        let said = overview.conversation.entries().map(|entry| {
            let (by, at) = (entry.author.clone(), entry.at);
            (&entry.written, From::Comment { by, at })
        });
        let on_code = self.comments.in_order().flat_map(|comment| {
            let comments = comment.thread.comments.iter().zip(&comment.written);
            comments.map(|(comment, written)| {
                let from = comment.on_forge.as_ref().map_or(From::You, |known| {
                    let (by, at) = (comment.author.clone().into(), known.at);
                    From::Comment { by, at }
                });
                (written, from)
            })
        });
        let store = images.store.read(cx);
        let mut listed: Vec<Listed> = Vec::new();
        for (written, from) in description.chain(said).chain(on_code) {
            for image in written.document.images() {
                let Some(source) = &image.source else {
                    continue;
                };
                let key = images.key(source);
                let is_listed = listed.iter().any(|it| it.key == key);
                if !is_listed && (source == shown || !is_badge(image, store.size(&key))) {
                    let from = from.clone();
                    listed.push(Listed { image, key, from });
                }
            }
        }
        listed
    }

    pub(super) fn image_gallery(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (shown, opened) = self.gallery.shown()?;
        let store = &self.images.as_ref()?.store;
        let listed = self.listed_images(&shown.source, cx);
        let at = place_of(&shown.source, &listed)?;
        let Listed { image, key, from } = &listed[at];
        let source = key.source.clone();
        let images = store.read(cx);
        let from = match from {
            From::Description => "In the description".to_owned(),
            From::You => "From you".to_owned(),
            From::Comment { by, at } => {
                format!("From {by}, {}", ago(self.projects.read(cx).now(), *at))
            }
        };
        let about = match images.facts(key) {
            Some(facts) => format!("{from} · {facts}"),
            None => from,
        };
        let keys: Rc<[ImageKey]> = listed.iter().map(|it| it.key.clone()).collect();
        let drawn = keys.clone();
        let store = store.clone();
        let viewer = ImageViewer::new(
            "image-viewer",
            listed.iter().map(|it| images.thumbnail(&it.key)),
            at,
            images.find(key),
            window.viewport_size(),
        )
        .name(image_name(&image.alt).to_owned())
        .about(about)
        .scroll(&shown.scroll)
        .keys(ViewerKeys {
            previous: shortcut(&PreviousImage, cx),
            next: shortcut(&NextImage, cx),
            close: shortcut(&ClosePopover, cx),
        })
        .on_go(Rc::new(view_callback_with(
            cx,
            move |this: &mut Self, at: usize, window, cx| {
                this.show_image(&keys[at].source, window, cx)
            },
        )))
        .on_drawn(Rc::new(move |drawn_at: usize, _, cx| {
            let key = drawn[drawn_at].clone();
            store.update(cx, |store: &mut ImageStore, cx| match drawn_at == at {
                true => store.drawn(key, cx),
                false => store.drawn_small(key, cx),
            })
        }))
        .on_close(popover::dismiss::<Shown, _>(cx))
        .on_open(move |_, cx| cx.open_url(&source));
        let everywhere = settings::Scope::Everywhere;
        Some(popover::modal::<Shown, _>(
            viewer, opened, everywhere, window, cx,
        ))
    }
}

fn place_of(source: &str, listed: &[Listed]) -> Option<usize> {
    listed.iter().position(|it| it.key.source == source)
}

#[cfg(test)]
mod tests;
