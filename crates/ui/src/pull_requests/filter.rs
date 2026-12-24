//! What narrows the list of open pull requests: words to search for, and at most one value for
//! each thing it can filter by.

use std::{cmp::Reverse, collections::HashMap, ops::Range};

use components::IconName;
use gpui::SharedString;
use model::{PullRequest, Verdict};
use strum::VariantArray;

/// What a filter can narrow by, in the order the bar shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, VariantArray)]
pub enum By {
    State,
    Review,
    Author,
    Label,
    Folder,
    Base,
    Size,
}

impl By {
    pub fn name(self) -> &'static str {
        match self {
            Self::State => "State",
            Self::Review => "Review",
            Self::Author => "Author",
            Self::Label => "Label",
            Self::Folder => "Folder",
            Self::Base => "Base",
            Self::Size => "Size",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::State => IconName::GitPullRequest,
            Self::Review => IconName::Eye,
            Self::Author => IconName::User,
            Self::Label => IconName::Tag,
            Self::Folder => IconName::Folder,
            Self::Base => IconName::GitBranch,
            Self::Size => IconName::FileDiff,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub enum State {
    /// Not a draft, with no conflicts and no failed checks.
    Ready,
    Draft,
    Conflicts,
    ChecksFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub enum Reviewed {
    NotYet,
    Approved,
    ChangesRequested,
    /// Commits were pushed after the newest review.
    NewSince,
}

/// Where a range of sizes can start and end, in lines changed. Past the last there's no limit.
const STOPS: [usize; 10] = [0, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000];

/// A range of sizes, from the stop at `from` up to the one at `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub from: usize,
    pub to: usize,
}

impl Size {
    pub const ANY: Self = Self {
        from: 0,
        to: STOPS.len(),
    };
    pub const UNDER_50: Self = Self { from: 0, to: 3 };
    const PRESETS: [Self; 3] = [
        Self::UNDER_50,
        Self { from: 0, to: 5 },
        Self {
            from: 7,
            to: STOPS.len(),
        },
    ];

    fn holds(self, lines: usize) -> bool {
        lines >= STOPS[self.from] && STOPS.get(self.to).is_none_or(|&end| lines < end)
    }

    /// The ends alone, such as `50 to 500`.
    pub fn range(self) -> String {
        let end = match STOPS.get(self.to) {
            Some(&end) => thousands(end),
            None => format!("{}+", thousands(STOPS[STOPS.len() - 1])),
        };
        format!("{} to {end}", thousands(STOPS[self.from]))
    }

    fn label(self) -> String {
        match (self.from, STOPS.get(self.to)) {
            (0, Some(&end)) => format!("Under {} lines", thousands(end)),
            (from, None) => format!("Over {} lines", thousands(STOPS[from])),
            _ => format!("{} lines", self.range()),
        }
    }
}

/// `4,058`.
fn thousands(count: usize) -> String {
    match count / 1000 {
        0 => count.to_string(),
        thousands => format!("{thousands},{:03}", count % 1000),
    }
}

/// How many of `pulls` are in each step between the sizes a range can end at.
pub fn sizes(pulls: &[PullRequest]) -> Vec<usize> {
    let step = |from| Size { from, to: from + 1 };
    let within = |size: Size| pulls.iter().filter(|pull| size.holds(pull.lines())).count();
    (0..STOPS.len()).map(|from| within(step(from))).collect()
}

/// One thing a pull request has to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    State(State),
    Review(Reviewed),
    Author(SharedString),
    Label(SharedString),
    Folder(SharedString),
    /// The branch it merges into.
    Base(SharedString),
    Size(Size),
}

impl Value {
    pub fn by(&self) -> By {
        match self {
            Self::State(_) => By::State,
            Self::Review(_) => By::Review,
            Self::Author(_) => By::Author,
            Self::Label(_) => By::Label,
            Self::Folder(_) => By::Folder,
            Self::Base(_) => By::Base,
            Self::Size(_) => By::Size,
        }
    }

    pub fn label(&self) -> SharedString {
        match self {
            Self::State(State::Ready) => "Ready".into(),
            Self::State(State::Draft) => "Draft".into(),
            Self::State(State::Conflicts) => "Conflicts".into(),
            Self::State(State::ChecksFailed) => "CI failed".into(),
            Self::Review(Reviewed::NotYet) => "Not reviewed yet".into(),
            Self::Review(Reviewed::Approved) => "Approved".into(),
            Self::Review(Reviewed::ChangesRequested) => "Changes requested".into(),
            Self::Review(Reviewed::NewSince) => "New since review".into(),
            Self::Author(name) | Self::Label(name) | Self::Folder(name) | Self::Base(name) => {
                name.clone()
            }
            Self::Size(size) => size.label().into(),
        }
    }

    fn holds(&self, pull: &PullRequest) -> bool {
        let failed = pull.checks.failed > 0;
        match self {
            Self::State(State::Ready) => !pull.draft && !pull.conflicts && !failed,
            Self::State(State::Draft) => pull.draft,
            Self::State(State::Conflicts) => pull.conflicts,
            Self::State(State::ChecksFailed) => failed,
            Self::Review(Reviewed::NotYet) => pull.reviews.is_empty(),
            Self::Review(Reviewed::Approved) => pull.verdict() == Some(Verdict::Approved),
            Self::Review(Reviewed::ChangesRequested) => {
                pull.verdict() == Some(Verdict::ChangesRequested)
            }
            Self::Review(Reviewed::NewSince) => pull.pushed_since_review(),
            Self::Author(name) => pull.author == *name,
            Self::Label(name) => pull.labels.iter().any(|label| label.name == *name),
            Self::Folder(name) => pull.folders.contains(name),
            Self::Base(name) => pull.base == *name,
            Self::Size(size) => size.holds(pull.lines()),
        }
    }

    /// What `by` can be set to for `pulls`, the names the most of them have first.
    pub fn choices(by: By, pulls: &[PullRequest]) -> Vec<Self> {
        match by {
            By::State => State::VARIANTS.iter().copied().map(Self::State).collect(),
            By::Review => (Reviewed::VARIANTS.iter().copied())
                .map(Self::Review)
                .collect(),
            By::Author => by_use(pulls.iter().map(|pull| &pull.author), Self::Author),
            By::Label => {
                let labels = pulls.iter().flat_map(|pull| &pull.labels);
                by_use(labels.map(|label| &label.name), Self::Label)
            }
            By::Folder => by_use(pulls.iter().flat_map(|pull| &pull.folders), Self::Folder),
            By::Base => by_use(pulls.iter().map(|pull| &pull.base), Self::Base),
            By::Size => Size::PRESETS.map(Self::Size).into(),
        }
    }
}

/// Each of `names` once as a `value`, the one that comes up most first.
fn by_use<'a>(
    names: impl Iterator<Item = &'a SharedString>,
    value: fn(SharedString) -> Value,
) -> Vec<Value> {
    let mut uses = HashMap::<_, usize>::new();
    for name in names {
        *uses.entry(name).or_default() += 1;
    }
    let mut uses: Vec<_> = uses.into_iter().collect();
    uses.sort_by_key(|&(name, count)| (Reverse(count), name));
    (uses.into_iter())
        .map(|(name, _)| value(name.clone()))
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub text: SharedString,
    /// In the bar's order.
    values: Vec<Value>,
}

impl Filter {
    pub fn of(values: impl IntoIterator<Item = Value>) -> Self {
        let mut filter = Self::default();
        for value in values {
            filter.set(value);
        }
        filter
    }

    pub fn value(&self, by: By) -> Option<&Value> {
        self.values.iter().find(|value| value.by() == by)
    }

    pub fn size(&self) -> Option<Size> {
        self.values.iter().find_map(|value| match value {
            Value::Size(size) => Some(*size),
            _ => None,
        })
    }

    /// Filters by `value`, in place of what it was by the same thing.
    pub fn set(&mut self, value: Value) {
        self.clear(value.by());
        self.values.push(value);
        self.values.sort_by_key(Value::by);
    }

    pub fn clear(&mut self, by: By) {
        self.values.retain(|value| value.by() != by);
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.values.is_empty()
    }

    /// Whether both find the same. A space typed around the words finds nothing else.
    pub fn finds_same_as(&self, other: &Self) -> bool {
        self.text.trim() == other.text.trim() && self.values == other.values
    }

    pub fn matches(&self, pull: &PullRequest) -> bool {
        let words = self.text.trim();
        let number = || words.trim_start_matches('#') == pull.number.to_string();
        let searched = [&pull.title, &pull.author];
        (words.is_empty()
            || searched.iter().any(|text| !self.found_in(text).is_empty())
            || number())
            && self.values.iter().all(|value| value.holds(pull))
    }

    /// Where the words searched for are in `text`, whatever the capitals of either.
    pub fn found_in(&self, text: &str) -> Vec<Range<usize>> {
        // Lowered a character at a time, as the text is, since a whole word can come out otherwise.
        let words: String = (self.text.trim().chars())
            .flat_map(char::to_lowercase)
            .collect();
        let mut found: Vec<Range<usize>> = Vec::new();
        for (start, _) in text.char_indices() {
            if found.last().is_some_and(|last| start < last.end) {
                continue;
            }
            let mut left = words.as_str();
            for (at, char) in text[start..].char_indices() {
                let rest = char
                    .to_lowercase()
                    .try_fold(left, |left, char| left.strip_prefix(char));
                let Some(rest) = rest else { break };
                left = rest;
                if left.is_empty() {
                    found.push(start..start + at + char.len_utf8());
                    break;
                }
            }
        }
        found
    }

    /// What to call it until it's named: everything it filters by.
    pub fn name(&self) -> SharedString {
        let values = self.values.iter().map(Value::label);
        let words = Some(SharedString::from(self.text.trim().to_string()));
        let parts: Vec<_> = values
            .chain(words)
            .filter(|part| !part.is_empty())
            .collect();
        match parts.is_empty() {
            true => "Everything".into(),
            false => parts.join(", ").into(),
        }
    }

    /// The icon of the first thing it filters by, passing over the state, which most filters set.
    pub fn icon(&self) -> IconName {
        (self.values.iter().map(Value::by))
            .find(|&by| by != By::State)
            .map_or(IconName::Filter, By::icon)
    }
}

#[cfg(test)]
mod tests;
