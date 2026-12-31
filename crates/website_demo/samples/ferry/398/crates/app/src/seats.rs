//! The step of a booking where someone picks a seat.

pub type TripId = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub row: u8,
    pub letter: char,
}

#[derive(Debug, Default)]
pub struct SeatPicker {
    trip: Option<TripId>,
    picked: Option<Seat>,
}

impl SeatPicker {
    /// Called each time the step comes on screen. The seat stays picked when someone goes back to
    /// it, unless they've changed the trip.
    pub fn open(&mut self, trip: TripId) {
        if self.trip.replace(trip) != Some(trip) {
            self.picked = None;
        }
    }

    pub fn pick(&mut self, seat: Seat) {
        self.picked = Some(seat);
    }

    pub fn picked(&self) -> Option<Seat> {
        self.picked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Seat = Seat {
        row: 12,
        letter: 'A',
    };

    #[test]
    fn going_back_keeps_the_seat() {
        let mut picker = SeatPicker::default();
        picker.open(1);
        picker.pick(WINDOW);
        picker.open(1);
        assert_eq!(picker.picked(), Some(WINDOW));
    }

    #[test]
    fn another_trip_starts_without_one() {
        let mut picker = SeatPicker::default();
        picker.open(1);
        picker.pick(WINDOW);
        picker.open(2);
        assert_eq!(picker.picked(), None);
    }
}
