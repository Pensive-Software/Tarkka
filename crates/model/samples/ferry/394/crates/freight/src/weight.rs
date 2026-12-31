//! What a truck pays for, and whether the ramp can hold it.

/// The most the ramp can hold, in all and under one axle.
const RAMP_KG: u32 = 44_000;
const AXLE_KG: u32 = 11_500;

/// Trucks pay by the tonne.
pub fn tonnes(kg: u32) -> u32 {
    kg / 1000
}

/// `axles_kg` is what the scale reads under each axle.
pub fn fits_the_ramp(axles_kg: &[u32]) -> bool {
    let total: u32 = axles_kg.iter().sum();
    total <= RAMP_KG && axles_kg.iter().all(|&kg| kg <= AXLE_KG)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_heavy_axle_is_too_much() {
        assert!(fits_the_ramp(&[9_000, 9_000, 9_000]));
        assert!(!fits_the_ramp(&[6_000, 12_000, 6_000]));
    }
}
