//! Asks the weather service for the wind at a harbor.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use crate::limits::Wind;

/// The service measures this often, so asking sooner gets the same answer.
const FRESH_FOR: Duration = Duration::from_secs(10 * 60);

pub trait Service {
    fn wind_at(&self, harbor: &str) -> Result<Wind, String>;
}

pub struct Forecast<S> {
    service: S,
    last: HashMap<String, (Instant, Wind)>,
}

impl<S: Service> Forecast<S> {
    pub fn new(service: S) -> Self {
        Self {
            service,
            last: HashMap::new(),
        }
    }

    pub fn wind_at(&mut self, harbor: &str) -> Result<Wind, String> {
        if let Some((at, wind)) = self.last.get(harbor)
            && at.elapsed() < FRESH_FOR
        {
            return Ok(*wind);
        }
        let wind = self.service.wind_at(harbor)?;
        self.last.insert(harbor.to_string(), (Instant::now(), wind));
        Ok(wind)
    }
}
