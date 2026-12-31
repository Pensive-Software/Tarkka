//! Asks the weather service for the wind at a harbor.

use crate::limits::Wind;

pub trait Service {
    fn wind_at(&self, harbor: &str) -> Result<Wind, String>;
}

pub struct Forecast<S> {
    service: S,
}

impl<S: Service> Forecast<S> {
    pub fn new(service: S) -> Self {
        Self { service }
    }

    pub fn wind_at(&mut self, harbor: &str) -> Result<Wind, String> {
        self.service.wind_at(harbor)
    }
}
