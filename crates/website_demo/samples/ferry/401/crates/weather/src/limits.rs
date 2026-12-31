//! The weather a boat may sail in.

/// Wind speeds in meters per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    /// Over the last ten minutes.
    pub average: f32,
    /// The strongest in that time.
    pub gust: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Boat {
    pub name: &'static str,
    /// The strongest wind it's approved for.
    pub limit: f32,
}

impl Boat {
    /// Goes by the gusts, since one is enough to push a boat into the pier.
    pub fn can_sail_in(&self, wind: Wind) -> bool {
        wind.gust < self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEDDA: Boat = Boat {
        name: "Hedda",
        limit: 17.0,
    };

    #[test]
    fn a_storm_keeps_it_in_the_harbor() {
        let storm = Wind {
            average: 24.0,
            gust: 31.0,
        };
        assert!(!HEDDA.can_sail_in(storm));
    }

    #[test]
    fn so_do_gusts_in_a_moderate_wind() {
        let gusty = Wind {
            average: 12.0,
            gust: 19.0,
        };
        assert!(!HEDDA.can_sail_in(gusty));
    }
}
