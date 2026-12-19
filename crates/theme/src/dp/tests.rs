use super::*;

#[test]
fn whole_and_half_pixels_land_exactly_at_the_default_rem() {
    for pixels in [1., 1.5, 5.5, 13., 28., 280., 680.] {
        assert_eq!(dp(pixels).to_pixels(px(REM)), px(pixels));
    }
    assert_eq!(dp(24.).to_pixels(px(20.)), px(30.));
}
