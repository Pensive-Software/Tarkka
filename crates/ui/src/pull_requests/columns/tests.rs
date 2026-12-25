use theme::DensityPreset;

use super::*;

#[test]
fn a_dragged_column_keeps_its_width_as_the_window_narrows() {
    let calm = DensityPreset::Calm.density();
    let mut columns = Columns::default();
    columns.fit(Fit::of(dp(1920.), &calm));
    let wide = columns.width(Column::Review);
    columns.drag(Column::Checks, dp(130.));
    let narrow = Fit::of(dp(980.), &calm);
    columns.fit(narrow);
    assert_eq!(columns.width(Column::Checks), dp(130.));
    assert!(columns.width(Column::Review) < wide);
    columns.reset(Column::Checks);
    assert_eq!(columns.width(Column::Checks), narrow.width(Column::Checks));
}
