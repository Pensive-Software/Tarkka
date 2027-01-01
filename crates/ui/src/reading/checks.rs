//! How a pull request's checks went, in one line that lists them when it's clicked.

use components::{
    DrawnApart as _, FadeText, Icon, IconButton, IconName, Spinner, guide_line, text_tooltip,
};
use gpui::{AnyElement, App, Context, Div, ElementId, SharedString, div, prelude::*};
use model::{Check, CheckState, Checks, PullRequest};
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use super::{
    ReadingView,
    facts::{Place, ROW},
};
use crate::{
    age::{age, took},
    view_callback,
};

/// Between a row's mark and its text.
const GAP: Dp = dp(9.);

/// Which checks are listed.
#[derive(Default)]
pub(super) struct ChecksList {
    /// Whether the checks are listed. A failed one lists them by itself.
    open: bool,
    /// Whether the ones that passed are listed under the others.
    passed_open: bool,
}

impl ChecksList {
    pub fn new(full: &PullRequest) -> Self {
        Self {
            open: failed(full),
            passed_open: false,
        }
    }
}

pub(super) fn failed(full: &PullRequest) -> bool {
    counts(full).failed > 0
}

/// Leaves out the skipped ones.
fn counts(full: &PullRequest) -> Checks {
    full.checks.iter().collect()
}

/// The checks in `state`, each with its place among them all, since two can share a name.
fn those(full: &PullRequest, state: CheckState) -> impl Iterator<Item = (usize, &Check)> {
    let checks = full.checks.iter().enumerate();
    checks.filter(move |(_, check)| check.state == state)
}

/// How the checks went, taken together. `None` without any.
fn summary(counts: Checks) -> Option<String> {
    let all = counts.total();
    let (some, how) = match (counts.failed, counts.running) {
        (0, 0) => (all, "passed"),
        (0, running) => (running, "running"),
        (failed, _) => (failed, "failed"),
    };
    (all > 0).then(|| match some == all {
        true => format!("{all} {how}"),
        false => format!("{some} of {all} {how}"),
    })
}

pub(super) fn check_icon(id: impl Into<ElementId>, state: CheckState, cx: &App) -> AnyElement {
    let colors = &cx.theme().colors;
    match state {
        CheckState::Running => Spinner::new(id)
            .size(IconSize::Medium)
            .color(colors.diff_modified)
            .into_any_element(),
        CheckState::Failed => failed_mark(cx).into_any_element(),
        CheckState::Passed | CheckState::Skipped => Icon::new(IconName::CircleCheck)
            .size(IconSize::Medium)
            .color(colors.diff_added)
            .into_any_element(),
    }
}

/// Marks what a failed check is about.
pub(super) fn failed_mark(cx: &App) -> Icon {
    Icon::new(IconName::CircleX)
        .size(IconSize::Medium)
        .color(cx.theme().colors.diff_removed)
}

/// The arrow of a row that lists more when it's clicked.
fn arrow(open: bool, cx: &App) -> Icon {
    Icon::new(match open {
        true => IconName::ChevronDown,
        false => IconName::ChevronRight,
    })
    .size(IconSize::Small)
    .color(cx.theme().colors.text_faint)
}

fn row() -> Div {
    div().flex().items_center().gap(GAP).h(ROW)
}

impl ReadingView {
    /// `None` without any checks.
    pub(super) fn checks_line(
        &self,
        list: &ChecksList,
        full: &PullRequest,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let counts = counts(full);
        let summary = summary(counts)?;
        let state = match (counts.failed, counts.running) {
            (0, 0) => CheckState::Passed,
            (0, _) => CheckState::Running,
            _ => CheckState::Failed,
        };
        let line = row()
            .id("checks")
            .debug_selector(|| "checks".into())
            .cursor_pointer()
            .whitespace_nowrap()
            .child(
                div()
                    .debug_selector(|| "checks-mark".into())
                    .flex_none()
                    .child(check_icon("checks-running", state, cx)),
            )
            .child(div().debug_selector(|| "checks-text".into()).child(summary))
            .child(arrow(list.open, cx))
            .on_click(self.turns(cx, |list| list.open = !list.open));
        Some(line)
    }

    /// Lists the failed ones first, then the ones still running, and the rest only when asked to,
    /// all along a guide from the line's mark. `None` while they aren't listed.
    pub(super) fn listed_checks(
        &self,
        list: &ChecksList,
        full: &PullRequest,
        place: Place,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !list.open {
            return None;
        }
        let first = [CheckState::Failed, CheckState::Running];
        let first = first.into_iter().flat_map(|state| those(full, state));
        let row_of = |(at, check)| self.check_row(at, check, place, cx);
        let mut rows: Vec<_> = first.map(row_of).collect();
        let passed = counts(full).passed;
        // With nothing else to list, there's nothing to fold them away from.
        let folds = !rows.is_empty() && passed > 0;
        if folds {
            let fold = row()
                .id("passed")
                .debug_selector(|| "passed-checks".into())
                .cursor_pointer()
                .text_color(cx.theme().colors.text_muted)
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .w(cx.density().icon(IconSize::Medium))
                        .child(arrow(list.passed_open, cx)),
                )
                .child(format!("{passed} passed"))
                .on_click(self.turns(cx, |list| list.passed_open = !list.passed_open));
            rows.push(fold.into_any_element());
        }
        if !folds || list.passed_open {
            rows.extend(those(full, CheckState::Passed).map(row_of));
        }
        // It can have nothing but skipped ones.
        if rows.is_empty() {
            return None;
        }
        let mark = cx.density().icon(IconSize::Medium);
        let guide = guide_line(mark / 2., cx.theme().colors.border)
            .debug_selector(|| "checks-guide".into());
        let listed = div().debug_selector(|| "listed-checks".into()).relative();
        Some(listed.pl(mark + GAP).child(guide).children(rows))
    }

    /// Changes which are listed, which makes the overview taller or shorter.
    fn turns(
        &self,
        cx: &Context<Self>,
        turn: impl Fn(&mut ChecksList) + 'static,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut App) + 'static {
        let turn = view_callback(cx, move |this: &mut Self, _, cx| {
            if let Some(overview) = this.overview_mut() {
                turn(&mut overview.checks);
                overview.measure_again();
            }
            cx.notify();
        });
        move |_, window, cx| turn(window, cx)
    }

    fn check_row(&self, at: usize, check: &Check, place: Place, cx: &Context<Self>) -> AnyElement {
        let colors = &cx.theme().colors;
        let now = self.projects.read(cx).now();
        let lasted = check.started.zip(check.ended);
        let lasted = lasted.and_then(|(started, ended)| ended.duration_since(started).ok());
        let word = match check.state {
            CheckState::Failed => "failed",
            _ => "passed",
        };
        let how: SharedString = match (check.state, check.started, lasted) {
            // The forge's clock can be ahead of this one.
            (CheckState::Running, Some(started), _) if started > now => "just started".into(),
            (CheckState::Running, Some(started), _) => {
                format!("running for {}", age(now, started)).into()
            }
            (CheckState::Running, None, _) => "waiting to start".into(),
            (_, _, Some(lasted)) => format!("{word} after {}", took(lasted)).into(),
            (_, _, None) => word.into(),
        };
        let log = check.log.clone();
        let log = log
            .filter(|_| check.state == CheckState::Failed)
            .map(|url| {
                let open = IconButton::new(("check-log", at), IconName::ArrowUpRight)
                    .tooltip("Open log")
                    .on_click(move |_, cx| cx.open_url(&url));
                // Lines its icon up with the marks of the people.
                div().flex_none().mr(dp(-5.)).child(open)
            });
        let faded = |text: SharedString| FadeText::new(text, |colors| colors.surface_app);
        let name = div()
            .min_w_0()
            // Beside the text, nothing but the way to its log follows it.
            .when(place == Place::Beside, |name| name.flex_1())
            .child(faded(check.name.clone()));
        let row = row()
            .id(("check", at))
            .debug_selector(|| format!("check:{}", check.name))
            .with_tooltip(text_tooltip(format!("{}: {how}", check.name).into()))
            .child(check_icon(("check-running", at), check.state, cx))
            .child(name.text_color(colors.text_strong));
        let row = match place {
            Place::Beside => row,
            Place::UnderTitle => row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .typeset(cx.density().small)
                    .text_color(colors.text_muted)
                    .child(faded(how)),
            ),
        };
        row.children(log).into_any_element()
    }
}
