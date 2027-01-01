use std::rc::Rc;

use gpui::{AnyElement, SharedString, div, prelude::*};
use markdown::Document;
use theme::{Dp, dp};

use super::{ItemGroup, ServerItem, ServerItems};
use crate::{Activity, IconName, Opened, TitleBar, TitleBarHead, TitleBarProject, Tone};

const BUILD_FAILED: &str = "\
Maven couldn't read the project, so its libraries are guessed from `pom.xml`. It's tried again once \
a build file changes, and [the plugin's page](https://example.com) says what else helps.

```
[ERROR] Non-resolvable parent POM for com.example:harbor-api:1.4.0-SNAPSHOT: The following \
artifacts could not be resolved: com.example:harbor-parent:pom:1.4.0-SNAPSHOT (absent): Could not \
find artifact com.example:harbor-parent:pom:1.4.0-SNAPSHOT in central \
(https://repo.maven.apache.org/maven2)
    'parent.relativePath' points at no local POM @ line 7, column 11
```";

fn item(tone: Tone, icon: Option<IconName>, label: &'static str) -> ServerItem {
    ServerItem {
        label: label.into(),
        icon,
        tone,
        description: None,
        actions: Vec::new(),
    }
}

fn read(markdown: &'static str) -> Option<(SharedString, Rc<Document>)> {
    Some((markdown.into(), Document::docs(markdown).into()))
}

fn build_failed() -> ServerItem {
    ServerItem {
        description: read(BUILD_FAILED),
        actions: vec!["Retry build".into()],
        ..item(Tone::Warning, Some(IconName::Wrench), "Build failed")
    }
}

fn no_jdk() -> ServerItem {
    ServerItem {
        description: read("Without one there's no `String` or `List`."),
        actions: vec![
            "Look again".into(),
            "Leave JDK types out from now on".into(),
        ],
        ..item(Tone::Error, None, "No JDK")
    }
}

fn version() -> ServerItem {
    item(Tone::Neutral, Some(IconName::Tag), "Java 21")
}

fn java(items: Vec<ServerItem>) -> ItemGroup {
    ItemGroup {
        server: "java-next".into(),
        items,
    }
}

fn rust() -> ItemGroup {
    ItemGroup {
        server: "rust-analyzer".into(),
        items: vec![item(Tone::Warning, None, "Workspace not loaded")],
    }
}

/// `items` in a title bar `width` wide, after a branch with a long name.
fn after_long_branch(id: &'static str, width: Dp) -> (&'static str, AnyElement) {
    let project = TitleBarProject {
        initial: "T".into(),
        name: "tarkka".into(),
        head: Some(TitleBarHead::Branch(
            "soopy/plugin-title-bar-items-for-servers".into(),
        )),
        worktrees: 5,
    };
    let items = ServerItems::new(vec![java(vec![version(), build_failed(), no_jdk()])]);
    let bar = TitleBar::new(Some(project)).notices(0, 3, false);
    let bar = div()
        .id(id)
        .w(width)
        .child(bar.controls(true).server_items(items));
    (id, bar.into_any_element())
}

/// `items` in a title bar, under its own `id`, with `room` for the card.
fn bar(id: &'static str, room: Dp, title_bar: TitleBar, items: ServerItems) -> AnyElement {
    div()
        .id(id)
        .w(dp(760.))
        .h(room)
        .child(title_bar.controls(true).server_items(items))
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("server_items", "gallery", || {
            let closed =
                |id, items: ServerItems| (id, bar(id, dp(44.), TitleBar::new(None), items));
            let open = |id, room, groups| {
                let opened = Some(Opened::highlighting(None));
                let items = ServerItems::new(groups).opened(opened);
                (id, bar(id, room, TitleBar::new(None), items))
            };
            let indexing = Activity::progress("indexing", 0.4).label("java-next: Indexing");
            let beside = "Beside its progress and held notices";
            let many = || vec![java(vec![version(), build_failed(), no_jdk()]), rust()];
            let long = ItemGroup {
                server: "A server with quite a long name".into(),
                items: vec![build_failed()],
            };
            crate::Gallery::new("ServerItems")
                .section(
                    "In the bar",
                    [
                        closed(
                            "A warning",
                            ServerItems::new(vec![java(vec![build_failed()])]),
                        ),
                        closed("An error", ServerItems::new(vec![java(vec![no_jdk()])])),
                        closed("Neutral", ServerItems::new(vec![java(vec![version()])])),
                        closed(
                            "Neutral, with no icon of its own",
                            ServerItems::new(vec![java(vec![item(
                                Tone::Neutral,
                                None,
                                "Preview features",
                            )])]),
                        ),
                        closed("Several", ServerItems::new(many())),
                        after_long_branch("With room to name one", dp(860.)),
                        after_long_branch("With room for an icon", dp(780.)),
                        after_long_branch("With no room", dp(690.)),
                        closed("A long name", ServerItems::new(vec![long])),
                        (
                            beside,
                            bar(
                                beside,
                                dp(44.),
                                TitleBar::new(None).activity(indexing).notices(0, 3, false),
                                ServerItems::new(vec![java(vec![build_failed()])]),
                            ),
                        ),
                    ],
                )
                .section(
                    "Open",
                    [
                        open(
                            "What a build said",
                            dp(420.),
                            vec![java(vec![build_failed()])],
                        ),
                        open("Several items and servers", dp(490.), many()),
                    ],
                )
                .into_any_element()
        })
        .size(900., 1960.),
    ]
}
