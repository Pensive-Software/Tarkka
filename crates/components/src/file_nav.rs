//! The rows of the file list beside the changes being read, on guide lines like the settings
//! list.

mod highlight;

use gpui::{
    AnyElement, App, Div, ElementId, FontWeight, HighlightStyle, Hsla, SharedString,
    StrikethroughStyle, Window, div, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, HAIRLINE, IconSize, ThemeColors, Typeset, dp};

use self::highlight::row_fill;
pub use self::highlight::{FileNavHighlight, NavPlace};
use crate::{
    Callback, DiffStat, FadeText, FileIcon, Icon, IconName, callback,
    hover::{TracksHover as _, hover_state},
};

/// Where the outermost guide runs, from a row's left edge, as in the settings list.
const GUIDE: Dp = dp(10.);
/// How much further in each level is.
const LEVEL: Dp = dp(12.);
/// From a level's guide to what's on it.
const LEAD: Dp = dp(10.);

/// Where the guide of level `depth` runs. The first level is a folder's arrow in from the edge.
fn guide(depth: usize) -> Dp {
    match depth {
        0 => GUIDE,
        depth => GUIDE + dp(4.) + LEVEL * depth as f32,
    }
}

/// The guide lines a row `depth` levels in crosses.
fn guides(depth: usize, colors: &ThemeColors) -> impl Iterator<Item = Div> + use<> {
    let color = colors.control_outline;
    (0..=depth).map(move |level| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(guide(level))
            .w(HAIRLINE)
            .bg(color)
    })
}

/// What a row stands for.
enum Kind {
    Folder {
        open: bool,
        read: usize,
        files: usize,
    },
    File {
        added: usize,
        removed: usize,
        deleted: bool,
        read: bool,
        note: Option<SharedString>,
    },
}

#[derive(IntoElement)]
pub struct FileNavRow {
    id: ElementId,
    name: SharedString,
    /// The folder a file is in, for a list with no folders of its own.
    folder: Option<SharedString>,
    depth: usize,
    kind: Kind,
    comments: usize,
    current: bool,
    filled: bool,
    hovered: bool,
    on_click: Option<Callback<()>>,
}

impl FileNavRow {
    pub fn file(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self::new(
            id.into(),
            name.into(),
            Kind::File {
                added: 0,
                removed: 0,
                deleted: false,
                read: false,
                note: None,
            },
        )
    }

    /// A folder with `read` of the `files` in it read.
    pub fn folder(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        open: bool,
        read: usize,
        files: usize,
    ) -> Self {
        Self::new(id.into(), name.into(), Kind::Folder { open, read, files })
    }

    fn new(id: ElementId, name: SharedString, kind: Kind) -> Self {
        Self {
            id,
            name,
            folder: None,
            depth: 0,
            kind,
            comments: 0,
            current: false,
            filled: false,
            hovered: false,
            on_click: None,
        }
    }

    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// Names the folder after a file, in a list with no folders of its own.
    pub fn in_folder(mut self, folder: impl Into<SharedString>) -> Self {
        self.folder = Some(folder.into());
        self
    }

    /// How many lines a file adds and removes, which show until it's read.
    pub fn lines(mut self, lines_added: usize, lines_removed: usize) -> Self {
        if let Kind::File { added, removed, .. } = &mut self.kind {
            (*added, *removed) = (lines_added, lines_removed);
        }
        self
    }

    /// What to say in place of the counts of a file with no lines changed.
    pub fn note(mut self, text: impl Into<SharedString>) -> Self {
        if let Kind::File { note, .. } = &mut self.kind {
            *note = Some(text.into());
        }
        self
    }

    /// Crosses out a file that's gone.
    pub fn deleted(mut self, is_deleted: bool) -> Self {
        if let Kind::File { deleted, .. } = &mut self.kind {
            *deleted = is_deleted;
        }
        self
    }

    /// Dims a file that's been read, with a check in place of its counts.
    pub fn read(mut self, is_read: bool) -> Self {
        if let Kind::File { read, .. } = &mut self.kind {
            *read = is_read;
        }
        self
    }

    pub fn comments(mut self, comments: usize) -> Self {
        self.comments = comments;
        self
    }

    /// The file being read, or a folder it's in. The highlight is drawn apart, since it slides.
    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    /// Fills the row as the highlight does, for one that doesn't move with the list.
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }

    /// Shows the hover state without a pointer, for mocks.
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }
}

/// The name, crossed out for a deleted file, with its folder after it in `faint`.
fn label(
    name: SharedString,
    folder: Option<SharedString>,
    deleted: bool,
    faint: Hsla,
    background: ColorRole,
) -> FadeText {
    let name_end = name.len();
    let text: SharedString = match folder {
        Some(folder) => format!("{name}  {folder}").into(),
        None => name,
    };
    let crossed = HighlightStyle {
        strikethrough: Some(StrikethroughStyle {
            thickness: HAIRLINE,
            color: None,
        }),
        ..HighlightStyle::default()
    };
    let faint = HighlightStyle {
        color: Some(faint),
        ..HighlightStyle::default()
    };
    let end = text.len();
    let highlights = [
        deleted.then_some((0..name_end, crossed)),
        (end > name_end).then_some((name_end..end, faint)),
    ];
    FadeText::new(text, background).highlights(highlights.into_iter().flatten())
}

impl RenderOnce for FileNavRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = hover_state(&self.id, window, cx);
        let over = self.hovered || *hovered.read(cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let small = |icon| {
            Icon::new(icon)
                .size(IconSize::Small)
                .color(colors.text_muted)
        };
        let top = self.depth == 0 && matches!(self.kind, Kind::Folder { .. });
        let start = match self.kind {
            Kind::Folder { .. } => guide(self.depth) + LEAD,
            Kind::File { .. } if self.folder.is_some() => GUIDE + dp(4.),
            Kind::File { .. } => guide(self.depth) + LEAD,
        };
        // An open folder leaves the highlight to the row in it that's current.
        let highlighted =
            self.filled || (self.current && !matches!(self.kind, Kind::Folder { open: true, .. }));
        let background: ColorRole = match (highlighted, over) {
            (true, _) => |colors| colors.surface_selected,
            (_, true) => |colors| colors.surface_hover,
            _ => |colors| colors.surface_panel,
        };
        let (leading, deleted, color): (AnyElement, _, _) = match &self.kind {
            Kind::Folder { open, .. } => {
                let arrow = match open {
                    true => IconName::ChevronDown,
                    false => IconName::ChevronRight,
                };
                let color = if self.current {
                    colors.text_strong
                } else {
                    colors.text
                };
                let arrow = Icon::new(arrow)
                    .size(IconSize::Small)
                    .color(colors.text_muted);
                (arrow.into_any_element(), false, color)
            }
            Kind::File { deleted, read, .. } => {
                let color = match (self.current, read) {
                    (true, _) => colors.text_strong,
                    (false, true) => colors.text_faint,
                    (false, false) => colors.text,
                };
                (
                    FileIcon::file(&self.name).into_any_element(),
                    *deleted,
                    color,
                )
            }
        };
        let trailing = match self.kind {
            Kind::File { read: true, .. } => small(IconName::Check).into_any_element(),
            Kind::File {
                note: Some(note), ..
            } => div()
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(note)
                .into_any_element(),
            Kind::File { added, removed, .. } => DiffStat::new(added, removed).into_any_element(),
            Kind::Folder { read, files, .. } if read == files => {
                small(IconName::Check).into_any_element()
            }
            Kind::Folder { read, files, .. } => div()
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(match read {
                    0 => files.to_string(),
                    read => format!("{read} of {files}"),
                })
                .into_any_element(),
        };
        let comments = (self.comments > 0).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .typeset(density.small)
                .text_color(colors.text)
                .child(small(IconName::MessageSquare))
                .child(self.comments.to_string())
        });
        let named = self.name.clone();
        let current = self.current;
        div()
            .id(self.id)
            .track_hover(hovered)
            .debug_selector(move || match current {
                true => format!("nav-current:{named}"),
                false => format!("nav:{named}"),
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .w_full()
            .h(density.row_height)
            .pl(start)
            .pr_3()
            .typeset(density.body)
            .text_color(color)
            .when(top, |row| row.font_weight(FontWeight::MEDIUM))
            .child(
                row_fill(density)
                    .h_full()
                    .when(self.filled, |fill| fill.bg(colors.surface_selected))
                    .when(over && !highlighted, |fill| fill.bg(colors.surface_hover)),
            )
            .children(
                self.folder
                    .is_none()
                    .then(|| guides(self.depth, colors))
                    .into_iter()
                    .flatten(),
            )
            .child(leading)
            .child(div().flex_1().min_w_0().child(label(
                self.name,
                self.folder,
                deleted,
                colors.faint_text(highlighted),
                background,
            )))
            .children(comments)
            .child(trailing)
            .when_some(self.on_click, |row, handler| {
                row.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    handler((), window, cx)
                })
            })
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::gallery::Panel;

    fn tree() -> Vec<AnyElement> {
        let file = |name: &'static str, depth| FileNavRow::file(name, name).depth(depth);
        let folder = |name: &'static str, depth, open, read, files| {
            FileNavRow::folder(name, name, open, read, files).depth(depth)
        };
        let at = NavPlace { row: 5., depth: 2 };
        let rows = [
            folder("docs", 0, false, 1, 1),
            folder("holds", 0, true, 1, 5).current(true),
            file("mod.rs", 1).lines(4, 1).read(true),
            file("keeper.rs", 1).lines(162, 0),
            folder("rules", 1, true, 0, 3).current(true),
            file("late_train.rs", 2)
                .lines(83, 263)
                .comments(5)
                .current(true),
            file("old_rules.rs", 2).lines(0, 64).deleted(true),
            file("a_rule_with_a_long_name.rs", 2)
                .lines(12, 3)
                .comments(1)
                .hovered(true),
            folder("sailing", 0, false, 3, 12).comments(2),
        ];
        [FileNavHighlight::fill(at).into_any_element()]
            .into_iter()
            .chain(rows.map(IntoElement::into_any_element))
            .chain([FileNavHighlight::guide(at).into_any_element()])
            .collect()
    }
    fn matches() -> Vec<AnyElement> {
        let found = |name: &'static str, folder: &'static str| {
            FileNavRow::file(name, name).in_folder(folder)
        };
        [
            found("late_train.rs", "rules")
                .lines(83, 263)
                .current(true)
                .filled(true),
            found("trains.toml", "config").lines(2, 2),
            found("old_train.rs", "trains").lines(0, 31).deleted(true),
            found("connecting_train_alert.rs", "notices").note("Moved"),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    vec![
        mock::Mock::component("file_nav", "gallery", || {
            let list = |rows: Vec<AnyElement>| {
                Panel::new(
                    dp(280.),
                    [div().relative().flex().flex_col().children(rows)],
                )
                .into_any_element()
            };
            crate::Gallery::new("FileNav")
                .section(
                    "Lists",
                    [
                        ("A tree, reading late_train.rs", list(tree())),
                        ("What a search found", list(matches())),
                    ],
                )
                .into_any_element()
        })
        .size(720., 460.),
    ]
}
