//! The shifts of a week, and who has each one.

use std::{collections::HashMap, sync::Mutex};

use thiserror::Error;

pub type ShiftId = u32;

#[derive(Debug, PartialEq, Eq, Error)]
pub enum TakeError {
    #[error("there's no such shift")]
    Unknown,
    #[error("{0} already has this shift")]
    Taken(String),
}

#[derive(Debug, Default)]
pub struct Rota {
    /// Without a name while nobody has it.
    shifts: Mutex<HashMap<ShiftId, Option<String>>>,
}

impl Rota {
    pub fn new(open: impl IntoIterator<Item = ShiftId>) -> Self {
        let shifts = open.into_iter().map(|id| (id, None)).collect();
        Self {
            shifts: Mutex::new(shifts),
        }
    }

    pub fn who_has(&self, id: ShiftId) -> Option<String> {
        self.shifts.lock().unwrap().get(&id).cloned().flatten()
    }

    /// Gives an open shift to `person`.
    pub fn take(&self, id: ShiftId, person: &str) -> Result<(), TakeError> {
        // Locked until the end, so nobody takes it between the check and the write.
        let mut shifts = self.shifts.lock().unwrap();
        match shifts.get_mut(&id) {
            None => Err(TakeError::Unknown),
            Some(Some(other)) => Err(TakeError::Taken(other.clone())),
            Some(open) => {
                *open = Some(person.to_string());
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn a_taken_shift_says_who_has_it() {
        let rota = Rota::new([7]);
        rota.take(7, "noor").unwrap();
        assert_eq!(rota.take(7, "leif"), Err(TakeError::Taken("noor".into())));
    }

    #[test]
    fn one_of_many_gets_the_shift() {
        let rota = Rota::new([7]);
        let took = thread::scope(|scope| {
            let people = ["noor", "leif", "ragna", "emil"];
            let asking = people.map(|person| scope.spawn(|| rota.take(7, person).is_ok()));
            asking.map(|asked| asked.join().unwrap())
        });
        assert_eq!(took.iter().filter(|&&took| took).count(), 1);
    }
}
