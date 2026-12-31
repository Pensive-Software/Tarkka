//! What a truck pays for, and whether the ramp can hold it.

/// The most the ramp can hold.
const RAMP_KG: u32 = 44_000;

/// Trucks pay by the tonne.
pub fn tonnes(kg: u32) -> u32 {
    kg / 1000
}

pub fn fits_the_ramp(kg: u32) -> bool {
    kg <= RAMP_KG
}
