//! The bookings of one berth.

use jiff::civil::Date;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Booking {
    pub boat: String,
    pub from: Date,
    pub nights: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Calendar {
    bookings: Vec<Booking>,
}

impl Calendar {
    pub fn add(&mut self, booking: Booking) {
        self.bookings.push(booking);
        self.bookings.sort_by_key(|booking| booking.from);
    }

    /// The boat that's there on the night of `date`.
    pub fn boat_on(&self, date: Date) -> Option<&str> {
        let there = |booking: &&Booking| {
            let nights = (date - booking.from).get_days();
            (0..i32::from(booking.nights)).contains(&nights)
        };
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
            from: date(2026, 6, 1),
            nights: 2,
        });
        assert_eq!(calendar.boat_on(date(2026, 6, 2)), Some("Hedda"));
        assert_eq!(calendar.boat_on(date(2026, 6, 3)), None);
    }
}
