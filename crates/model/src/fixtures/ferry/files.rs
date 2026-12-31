//! The ferry company's files and the ones each sample pull request changes, from `samples/ferry`.

use super::BERTHS;
use crate::{Version, fixtures::fake_git::Tree};

type Files = &'static [(&'static str, &'static str)];

macro_rules! files {
    ($folder:literal, [$($path:literal),* $(,)?]) => {
        &[$((
            $path,
            include_str!(concat!("../../../samples/ferry/", $folder, "/", $path)),
        )),*]
    };
}

/// Those on the main branch.
const MAIN: Files = files!(
    "main",
    [
        ".gitignore",
        ".tarkka/project.toml",
        "Cargo.toml",
        "README.md",
        "crates/accounts/Cargo.toml",
        "crates/accounts/src/lib.rs",
        "crates/accounts/src/price.rs",
        "crates/app/Cargo.toml",
        "crates/app/src/lib.rs",
        "crates/app/src/seats.rs",
        "crates/app/src/timetable.rs",
        "crates/berths/Cargo.toml",
        "crates/berths/src/calendar.rs",
        "crates/berths/src/lib.rs",
        "crates/freight/Cargo.toml",
        "crates/freight/src/lib.rs",
        "crates/freight/src/weight.rs",
        "crates/kiosk/Cargo.toml",
        "crates/kiosk/src/config.rs",
        "crates/kiosk/src/lib.rs",
        "crates/kiosk/src/order.rs",
        "crates/kiosk/src/payment.rs",
        "crates/kiosk/src/screen.rs",
        "crates/kiosk/src/terminal.rs",
        "crates/kiosk/tests/payment.rs",
        "crates/rota/Cargo.toml",
        "crates/rota/src/lib.rs",
        "crates/rota/src/shifts.rs",
        "crates/signs/Cargo.toml",
        "crates/signs/src/delay.rs",
        "crates/signs/src/feed.rs",
        "crates/signs/src/lib.rs",
        "crates/weather/Cargo.toml",
        "crates/weather/src/forecast.rs",
        "crates/weather/src/lib.rs",
        "crates/weather/src/limits.rs",
        "docs/kiosk.md"
    ]
);

/// The commands its Run button offers.
pub(super) const PROJECT_FILE: &str =
    include_str!("../../../samples/ferry/main/.tarkka/project.toml");

/// What the main worktree's newest commit changes.
const TURNS: Files = files!(
    "turns",
    ["crates/signs/src/lib.rs", "crates/signs/src/turns.rs"]
);

/// What's uncommitted there.
const WORKING: Files = files!(
    "working",
    [
        "crates/signs/src/delay.rs",
        "crates/signs/src/turns.rs",
        "docs/signs.md"
    ]
);

fn changed(number: usize) -> Files {
    match number {
        413 => files!("413", ["Cargo.toml"]),
        412 => files!(
            "412",
            [
                "crates/kiosk/src/config.rs",
                "crates/kiosk/src/lib.rs",
                "crates/kiosk/src/payment.rs",
                "crates/kiosk/src/retry.rs",
                "crates/kiosk/src/screen.rs",
                "crates/kiosk/src/terminal.rs",
                "crates/kiosk/tests/payment.rs",
                "docs/kiosk.md"
            ]
        ),
        411 => files!("411", ["crates/signs/src/feed.rs"]),
        409 => files!("409", ["crates/rota/src/shifts.rs"]),
        407 => files!("407", ["crates/berths/src/calendar.rs"]),
        405 => files!("405", ["crates/berths/src/calendar.rs"]),
        403 => files!("403", ["crates/signs/src/delay.rs"]),
        401 => files!("401", ["crates/weather/src/limits.rs"]),
        400 => files!("400", ["crates/app/src/timetable.rs"]),
        398 => files!("398", ["crates/app/src/seats.rs"]),
        396 => files!("396", ["crates/freight/src/weight.rs"]),
        394 => files!("394", ["crates/freight/src/weight.rs"]),
        390 => files!("390", ["crates/accounts/src/price.rs"]),
        388 => files!("388", ["crates/weather/src/forecast.rs"]),
        _ => panic!("there's no sample #{number}"),
    }
}

fn tree(files: Files) -> Tree {
    let version = |&(path, text): &(&str, &str)| (path.into(), Version::Text(text.into()));
    files.iter().map(version).collect()
}

pub(super) fn on_main() -> Tree {
    tree(MAIN)
}

pub(super) fn turns() -> Tree {
    tree(TURNS)
}

pub(super) fn working() -> Tree {
    tree(WORKING)
}

/// The files that `number` changes, before and after.
pub(super) fn trees(number: usize) -> (Tree, Tree) {
    let [lower, upper] = BERTHS;
    let main = match number == upper {
        true => changed(lower),
        false => MAIN,
    };
    let head = tree(changed(number));
    let mut base = tree(main);
    base.retain(|path, _| head.contains_key(path));
    (base, head)
}
