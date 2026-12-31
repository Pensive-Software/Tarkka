//! The bookings of one berth.

use std::ops::Range;

use jiff::civil::Date;
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Booking {
    pub boat: String,
    /// From the day it arrives up to the day it leaves.
    pub days: Range<Date>,
}

#[derive(Debug, PartialEq, Eq, Error)]
#[error("{boat} has the berth from {} to {}", days.start, days.end)]
pub struct Overlap {
    pub boat: String,
    pub days: Range<Date>,
}

#[derive(Clone, Debug, Default)]
pub struct Calendar {
    bookings: Vec<Booking>,
}

impl Calendar {
    /// Fails with the booking that's in the way, if there is one. A boat can arrive on the day
    /// another one leaves.
    pub fn add(&mut self, booking: Booking) -> Result<(), Overlap> {
        let days = &booking.days;
        let overlaps = |it: &&Booking| it.days.start < days.end && days.start < it.days.end;
        if let Some(other) = self.bookings.iter().find(overlaps) {
            return Err(Overlap {
                boat: other.boat.clone(),
                days: other.days.clone(),
            });
        }
        self.bookings.push(booking);
        self.bookings.sort_by_key(|booking| booking.days.start);
        Ok(())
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

    fn booking(boat: &str, from: i8, to: i8) -> Booking {
        Booking {
            boat: boat.into(),
            days: date(2026, 6, from)..date(2026, 6, to),
        }
    }

    #[test]
    fn a_berth_holds_one_boat_at_a_time() {
        let mut calendar = Calendar::default();
        calendar.add(booking("Hedda", 1, 3)).unwrap();
        let overlap = calendar.add(booking("Runa", 2, 5)).unwrap_err();
        assert_eq!(overlap.boat, "Hedda");
        assert_eq!(calendar.add(booking("Runa", 3, 5)), Ok(()));
    }

    #[test]
    fn a_boat_leaves_after_its_last_night() {
        let mut calendar = Calendar::default();
        calendar.add(booking("Hedda", 1, 3)).unwrap();
        assert_eq!(calendar.boat_on(date(2026, 6, 2)), Some("Hedda"));
        assert_eq!(calendar.boat_on(date(2026, 6, 3)), None);
    }
}
