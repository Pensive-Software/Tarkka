//! The departures on the search page.

use std::{fs, sync::LazyLock};

/// Read once, the first time someone searches.
static TIMETABLE: LazyLock<Vec<Departure>> = LazyLock::new(|| {
    let text = fs::read_to_string("timetable.csv").unwrap_or_default();
    let mut all = parse(&text);
    all.sort_by(|a, b| a.time.cmp(&b.time));
    all
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Departure {
    pub from: String,
    pub to: String,
    pub time: String,
}

fn parse(text: &str) -> Vec<Departure> {
    let departure = |line: &str| {
        let mut fields = line.split(',').map(|field| field.trim().to_string());
        Some(Departure {
            from: fields.next()?,
            to: fields.next()?,
            time: fields.next()?,
        })
    };
    text.lines().filter_map(departure).collect()
}

/// The departures from `harbor`, in the order they leave.
pub fn from(harbor: &str) -> impl Iterator<Item = &'static Departure> {
    TIMETABLE.iter().filter(move |it| it.from == harbor)
}
