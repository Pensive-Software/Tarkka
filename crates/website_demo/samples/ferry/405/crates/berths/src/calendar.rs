//! The bookings of one berth.

use std::ops::Range;

use jiff::civil::Date;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Booking {
    pub boat: String,
    /// From the day it arrives up to the day it leaves.
    pub days: Range<Date>,
}

#[derive(Clone, Debug, Default)]
pub struct Calendar {
    bookings: Vec<Booking>,
}

impl Calendar {
    pub fn add(&mut self, booking: Booking) {
        self.bookings.push(booking);
        self.bookings.sort_by_key(|booking| booking.days.start);
    }

    /// The boat that's there on the night of `date`.
    pub fn boat_on(&self, date: Date) -> Option<&str> {
        let there = |booking: &&Booking| booking.days.contains(&date);
        self.bookings.iter().find(there).map(|it| it.boat.as_str())
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_boat_leaves_after_its_last_night() {
        let mut calendar = Calendar::default();
        calendar.add(Booking {
            boat: "Hedda".into(),
            days: date(2026, 6, 1)..date(2026, 6, 3),
        });
        assert_eq!(calendar.boat_on(date(2026, 6, 2)), Some("Hedda"));
        assert_eq!(calendar.boat_on(date(2026, 6, 3)), None);
    }
}
