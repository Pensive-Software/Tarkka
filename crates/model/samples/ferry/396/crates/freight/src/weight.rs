//! What a truck pays for, and whether the ramp can hold it.

/// The most the ramp can hold.
const RAMP_KG: u32 = 44_000;

/// Trucks pay by the tonne, and for the whole of the last one.
pub fn tonnes(kg: u32) -> u32 {
    kg.div_ceil(1000)
}

pub fn fits_the_ramp(kg: u32) -> bool {
    kg <= RAMP_KG
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_started_tonne_counts() {
        assert_eq!(tonnes(12_000), 12);
        assert_eq!(tonnes(12_001), 13);
    }
}
