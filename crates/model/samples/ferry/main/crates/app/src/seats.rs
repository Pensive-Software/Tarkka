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
    /// Called each time the step comes on screen.
    pub fn open(&mut self, trip: TripId) {
        self.trip = Some(trip);
        self.picked = None;
    }

    pub fn pick(&mut self, seat: Seat) {
        self.picked = Some(seat);
    }

    pub fn picked(&self) -> Option<Seat> {
        self.picked
    }
}
