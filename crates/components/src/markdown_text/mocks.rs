use std::{ops::Range, rc::Rc};

use gpui::{App, Window, div, prelude::*};
use markdown::Document;
use theme::{ActiveTheme, dp};

use super::{CodeLook, MarkdownText, SuggestedLine};
use crate::LineKind;

/// A pull request's description, with a bit of everything in it.
const DESCRIPTION: &str = r##"# Hold boats for late trains

A boat now waits when a train that feeds it is **late**, up to a limit the harbor office sets. Follows up on #402 and [the office's request](https://harbor.example/requests/12).

## What changes

- `Keeper` decides which boats wait, and for *how long*
- The screens on the pier say so
  - in words, for people who have them read out
  - and as a time
- ~~Trains can wait for boats~~ later

1. Read the train's time
2. Compare it with the boat's

- [x] Holds end when the boat leaves
- [ ] Say why on the screens

> The office asked for three minutes at most.
> Longer needs a phone call.

> [!WARNING]
> Run `migrate_holds` before this goes out, or the first late train of the day has nowhere to go.

### Limits

| Pier | Longest hold | Last boat |
|---|--:|:-:|
| North pier | 10 min | 22:40 |
| Mill island | 4 min | `none` |

```rust
/// How long a boat waits for a train.
pub fn hold(train: &Train) -> Option<Duration> {
    train.late_by().filter(|late| *late < LAST_CALL)
}
```

![The screen on the north pier](https://harbor.example/screen.png)

<details>
<summary>How it was tried</summary>

With last week's timetable.

</details>

---

Closes #398."##;

const WIDE: &str = r#"The third row is wrong:

| Sailing | Train | Late by | Held for | Left at | What the screens said |
|---|---|---|---|---|---|
| 07:20 North pier | 06:55 from Alder | 3 min | 2 min | 07:22 | Waiting for the 06:55 |
| 09:40 North pier | 09:12 from Alder | 14 min | 10 min | 09:50 | Waiting for the 09:12, then nothing |
| 10:05 Mill island | 09:41 from Fenwick | 6 min | 4 min | 10:09 | On time, which is wrong |

It comes from here:

```rust
let holds = timetable.sailings().filter(|sailing| sailing.waits_for(&train)).map(|sailing| sailing.hold(train.late_by()));
```

| Case | What happens |
|---|---|
| The train is cancelled | It counts as late forever, so its boat waits the full ten minutes for nobody and then leaves |
| Two trains are late | The second hold replaces the first |"#;

const SUGGESTION: &str = "Name the pier too:\n\n```suggestion\n    write!(f, \"Held at {} for the {}\", hold.pier, hold.train)\n```";

/// A document at a comment's width, or `width` wide.
#[derive(IntoElement)]
struct Sample {
    id: &'static str,
    markdown: &'static str,
    width: f32,
    turned: bool,
    pointed: bool,
    look: Vec<CodeLook>,
}

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = dp(self.width);
        let document = Rc::new(Document::comment(self.markdown));
        div().w(width).text_color(cx.theme().colors.text).child(
            MarkdownText::new(self.id, document, width.to_pixels(window.rem_size()))
                .turned(self.turned.then_some(0))
                .pointed(self.pointed)
                .look(self.look.into()),
        )
    }
}

fn sample(id: &'static str, markdown: &'static str, width: f32) -> Sample {
    Sample {
        id,
        markdown,
        width,
        turned: false,
        pointed: false,
        look: Vec::new(),
    }
}

/// The line the suggestion would replace, and the one in its place.
fn replaced() -> CodeLook {
    let line = |kind, text: &'static str, changed: Range<usize>| SuggestedLine {
        kind,
        number: Some(31),
        text: text.into(),
        colors: Vec::new(),
        changed: vec![changed],
    };
    CodeLook {
        colors: Vec::new(),
        lines: vec![
            line(
                LineKind::Removed,
                "    write!(f, \"Held for the {}\", hold.train)",
                20..23,
            ),
            line(
                LineKind::Added,
                "    write!(f, \"Held at {} for the {}\", hold.pier, hold.train)",
                20..25,
            ),
        ],
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("markdown_text", "description", || {
            let description = Sample {
                turned: true,
                ..sample("description", DESCRIPTION, 700.)
            };
            crate::Gallery::new("MarkdownText")
                .section(
                    "A description",
                    [("Everything it has", description.into_any_element())],
                )
                .into_any_element()
        })
        .size(780., 1030.),
        mock::Mock::component("markdown_text", "gallery", || {
            let pointed = Sample {
                pointed: true,
                ..sample("pointed", WIDE, 560.)
            };
            let known = Sample {
                look: vec![replaced()],
                ..sample("known", SUGGESTION, 560.)
            };
            crate::Gallery::new("MarkdownText")
                .section(
                    "Wider than there's room for",
                    [
                        ("At rest", sample("rest", WIDE, 560.).into_any_element()),
                        ("With the pointer on them", pointed.into_any_element()),
                    ],
                )
                .section(
                    "A suggested change",
                    [
                        ("With the line it replaces", known.into_any_element()),
                        (
                            "Without",
                            sample("unknown", SUGGESTION, 560.).into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(1220., 730.),
    ]
}
