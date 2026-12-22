//! Pieces of invented Rust that the reading samples' files are put together from, each before
//! and after an edit.

/// A piece of a file. `~name~` stands for the file's noun and `~Name~` for its type.
pub(super) struct Block {
    pub(super) old: &'static str,
    pub(super) new: &'static str,
}

pub(super) const BLOCKS: &[Block] = &[
    Block {
        old: "\
/// One ~name~ as the timetable lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct ~Name~ {
    pub id: u32,
    pub pier: String,
    leaves: Minutes,
}
",
        new: "\
/// One ~name~ as the timetable lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct ~Name~ {
    pub id: ~Name~Id,
    pub pier: Pier,
    leaves: Minutes,
    /// Set while it waits for a late train.
    held: Option<Hold>,
}
",
    },
    Block {
        old: "\
impl ~Name~ {
    pub fn leaves(&self) -> Minutes {
        self.leaves
    }

    pub fn is_boarding(&self, now: Minutes) -> bool {
        now + BOARDING >= self.leaves && now < self.leaves
    }
}
",
        new: "\
impl ~Name~ {
    pub fn leaves(&self) -> Minutes {
        self.leaves + self.held.as_ref().map_or(0, |hold| hold.minutes)
    }

    pub fn is_boarding(&self, now: Minutes) -> bool {
        now + BOARDING >= self.leaves() && now < self.leaves()
    }
}
",
    },
    Block {
        old: "\
pub fn read_~name~(line: &str) -> Option<~Name~> {
    let mut fields = line.split(',');
    let id = fields.next()?.parse().ok()?;
    let pier = fields.next()?.trim().to_string();
    let leaves = minutes(fields.next()?)?;
    Some(~Name~ { id, pier, leaves })
}
",
        new: "\
pub fn read_~name~(line: &str) -> Result<~Name~, ReadError> {
    let mut fields = line.split(',').map(str::trim);
    let mut field = |name| fields.next().ok_or(ReadError::Missing(name));
    let id = field(\"id\")?.parse()?;
    let pier = Pier::named(field(\"pier\")?)?;
    let leaves = minutes(field(\"leaves\")?)?;
    Ok(~Name~ { id, pier, leaves, held: None })
}
",
    },
    Block {
        old: "\
impl fmt::Display for ~Name~ {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, \"{} from {}\", clock(self.leaves), self.pier)
    }
}
",
        new: "\
impl fmt::Display for ~Name~ {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, \"{} from {}\", clock(self.leaves()), self.pier)?;
        match &self.held {
            Some(hold) => write!(f, \", waiting for {}\", hold.train),
            None => Ok(()),
        }
    }
}
",
    },
    Block {
        old: "\
/// The ~name~s that still leave today, soonest first.
pub fn upcoming(all: &[~Name~], now: Minutes) -> Vec<&~Name~> {
    let mut left: Vec<_> = all.iter().filter(|~name~| ~name~.leaves > now).collect();
    left.sort_by_key(|~name~| ~name~.leaves);
    left
}
",
        new: "\
/// The ~name~s that still leave today, soonest first.
pub fn upcoming(all: &[~Name~], now: Minutes) -> Vec<&~Name~> {
    let mut left: Vec<_> = all.iter().filter(|~name~| ~name~.leaves() > now).collect();
    left.sort_by_key(|~name~| (~name~.leaves(), ~name~.id));
    left
}
",
    },
    Block {
        old: "\
const BOARDING: Minutes = 10;
const LAST_CALL: Minutes = 2;
",
        new: "\
const BOARDING: Minutes = 12;
const LAST_CALL: Minutes = 3;
",
    },
    Block {
        old: "\
fn announce(~name~: &~Name~, screens: &mut Screens) {
    for screen in screens.at(&~name~.pier) {
        screen.show(~name~.to_string());
    }
}
",
        new: "\
fn announce(~name~: &~Name~, screens: &mut Screens) {
    let text = ~name~.to_string();
    for screen in screens.at(&~name~.pier).filter(|screen| screen.is_on() && !screen.is_reserved()) {
        screen.show(text.clone());
    }
}
",
    },
    Block {
        old: "\
#[test]
fn a_~name~_reads_back() {
    let ~name~ = read_~name~(\"7, North pier, 09:40\").unwrap();
    assert_eq!(~name~.to_string(), \"09:40 from North pier\");
}
",
        new: "\
#[test]
fn a_~name~_reads_back() {
    let ~name~ = read_~name~(\"7, North pier, 09:40\").expect(\"a full line\");
    assert_eq!(~name~.to_string(), \"09:40 from North pier\");
}

#[test]
fn a_held_~name~_says_what_it_waits_for() {
    let ~name~ = sample().hold(Hold::new(\"the 09:12\", 6));
    assert_eq!(~name~.to_string(), \"09:46 from North pier, waiting for the 09:12\");
}
",
    },
];

pub(super) const HEAD: Block = Block {
    old: "\
use std::fmt;

use crate::{Minutes, clock, minutes, screens::Screens};
",
    new: "\
use std::fmt;

use crate::{Minutes, Pier, clock, holds::Hold, minutes, screens::Screens};
",
};

pub(super) const MANIFEST: Block = Block {
    old: "\
[package]
name = \"ferry\"
version = \"0.8.2\"
edition = \"2024\"

[dependencies]
anyhow = \"1\"
serde = { version = \"1\", features = [\"derive\"] }
toml = \"0.9\"
",
    new: "\
[package]
name = \"ferry\"
version = \"0.9.0\"
edition = \"2024\"

[dependencies]
anyhow = \"1\"
futures = \"0.3\"
serde = { version = \"1\", features = [\"derive\"] }
toml = \"0.9\"
",
};

pub(super) const GUIDE: &str = "\
# Holding a boat

A boat waits when a train that feeds it runs late, for up to eight minutes.

- The pier's screens say which train it waits for.
- The boats after it keep their times.
- The harbor office can end a hold early.
";
