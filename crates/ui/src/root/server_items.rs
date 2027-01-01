//! What the shown worktree's language servers say in the title bar, and the card that lists it
//! with what to do about it.

use components::{ClickedAction, IconName, ItemGroup, ServerItem, ServerItems, Tone};
use gpui::{Context, SharedString, Window};
use markdown::Document;
use model::{Desktop, ItemIcon, ItemTone};

use super::{ButtonMenu, Tarkka};
use crate::{
    popover::{self, PopoverHost},
    view_callback, view_callback_with,
};

impl Tarkka {
    /// What the shown worktree's servers say, if anything.
    pub(super) fn server_items(&self, cx: &Context<Self>) -> Option<ServerItems> {
        let (_, worktree) = self.shown_worktree(cx)?;
        let shown = self.projects.read(cx).language_server_items(worktree);
        if shown.is_empty() {
            return None;
        }
        let desktop = Desktop::global(cx);
        let opened = self.button_menu.opened(&ButtonMenu::ServerItems);
        let read = |description: &String| {
            let written = desktop.shown_in(description);
            let document = Document::docs(&written);
            (written, document.into())
        };
        let item = |item: &model::ServerItem| ServerItem {
            label: item.label.clone().into(),
            icon: item.icon.map(icon),
            tone: match item.tone {
                ItemTone::Neutral => Tone::Neutral,
                ItemTone::Warning => Tone::Warning,
                ItemTone::Error => Tone::Error,
            },
            // Only the open card shows them.
            description: (item.description.as_ref())
                .filter(|_| opened.is_some())
                .map(read),
            actions: (item.actions.iter())
                .map(|action| SharedString::from(action.label.clone()))
                .collect(),
        };
        let groups = shown.iter().map(|shown| ItemGroup {
            server: shown.server.clone().into(),
            items: shown.items.iter().map(item).collect(),
        });
        let items = ServerItems::new(groups.collect());
        let worktree = worktree.to_path_buf();
        let act = move |this: &mut Self,
                        clicked: ClickedAction,
                        _: &mut Window,
                        cx: &mut Context<Self>| {
            let server = &shown[clicked.group];
            let item = &server.items[clicked.item];
            let (provider, action) = (&server.provider, &item.actions[clicked.action].id);
            let projects = this.projects.read(cx);
            projects.act_on_language_server_item(&worktree, provider, &item.id, action);
        };
        let items = items
            .opened(opened)
            .on_action(view_callback_with(cx, act))
            .on_open(view_callback(cx, |this: &mut Self, window, cx| {
                this.open_popover(ButtonMenu::ServerItems, window, cx)
            }))
            .on_close(popover::dismiss::<ButtonMenu, _>(cx));
        Some(items)
    }
}

fn icon(icon: ItemIcon) -> IconName {
    match icon {
        ItemIcon::Build => IconName::Wrench,
        ItemIcon::Library => IconName::BookOpen,
        ItemIcon::Index => IconName::Layers,
        ItemIcon::File => IconName::File,
        ItemIcon::Folder => IconName::Folder,
        ItemIcon::Network => IconName::Globe,
        ItemIcon::Tests => IconName::FlaskConical,
        ItemIcon::Version => IconName::Tag,
        ItemIcon::Time => IconName::Clock,
    }
}
