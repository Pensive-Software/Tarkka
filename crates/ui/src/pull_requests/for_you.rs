//! For you: the pull requests with something to do with the person looking, in groups.

use components::IconName;
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*};
use model::PullRequest;
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{
    look::{AMBER, BLUE, Look, YOURS},
    page::{Page, centered, nothing, wheel_layer},
    row::RowId,
};

struct Group<'a> {
    name: &'static str,
    look: Look,
    /// Each pull request, with the name of the file the person's branch changes too.
    pulls: Vec<(&'a PullRequest, Option<SharedString>)>,
}

impl Page {
    fn grouped<'a>(&self, cx: &'a Context<Self>) -> Vec<Group<'a>> {
        let Some(pulls) = self.finder.read(cx).pulls() else {
            return Vec::new();
        };
        let wanted = pulls.wanted.iter().filter_map(|&number| pulls.get(number));
        let nearby = pulls.nearby.iter().filter_map(|(number, path)| {
            let file = path.file_name()?.to_string_lossy().into_owned();
            Some((pulls.get(*number)?, Some(file.into())))
        });
        let yours = pulls.open.iter().filter(|pull| pull.author == pulls.me);
        let groups = [
            Group {
                name: "Needs your review",
                look: Look::new(IconName::Eye, AMBER),
                pulls: wanted.map(|pull| (pull, None)).collect(),
            },
            Group {
                name: "Recommended",
                look: Look::new(IconName::LocateFixed, BLUE),
                pulls: nearby.collect(),
            },
            Group {
                name: "Yours",
                look: YOURS,
                pulls: yours.map(|pull| (pull, None)).collect(),
            },
        ];
        (groups.into_iter())
            .filter(|group| !group.pulls.is_empty())
            .collect()
    }

    pub(super) fn groups(&self, cx: &Context<Self>) -> Div {
        let groups = self.grouped(cx);
        let empty = groups.is_empty();
        let groups = groups
            .iter()
            .enumerate()
            .map(|(index, group)| centered().child(self.group(index, group, cx)));
        let list = div()
            .id("for-you")
            .flex()
            .flex_col()
            .gap_5()
            .size_full()
            .py_5()
            .overflow_hidden()
            .track_scroll(self.groups_glide.handle())
            .children(groups)
            .when(empty, |list| {
                list.child(nothing("Nothing needs you right now", cx))
            });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(list)
            .child(wheel_layer(&self.groups_glide, cx))
    }

    fn group(&self, index: usize, group: &Group, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let shares_files = group.pulls.iter().any(|(_, file)| file.is_some());
        let title = div()
            .flex()
            .items_center()
            .gap(dp(10.))
            .child(group.look.icon(colors).size(IconSize::Large))
            .child(
                div()
                    .typeset(density.body)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text_strong)
                    .child(group.name),
            );
        let last = group.pulls.len() - 1;
        // A corner of the frame's own radius would leave a gap inside its border.
        let corner = density.radius_lg - dp(1.);
        let rows = group.pulls.iter().enumerate().map(|(at, (pull, file))| {
            let id = RowId {
                group: index,
                number: pull.number,
            };
            self.row(id, at % 2 == 1, pull, file.clone(), cx)
                .when(at == last, |row| row.rounded_b(corner))
        });
        div()
            .flex()
            .flex_none()
            .flex_col()
            .overflow_hidden()
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.border)
            .child(
                self.headings(index, title, shares_files, cx)
                    .h(density.row_height + dp(12.))
                    .pl_6()
                    .rounded_t(corner)
                    .border_b_1()
                    .border_color(colors.border),
            )
            .children(rows)
    }
}
