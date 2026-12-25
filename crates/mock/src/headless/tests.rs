use gpui::{IntoElement, div};

use crate::Mock;

#[test]
#[should_panic(expected = "crates/components/tests/render")]
fn a_render_in_a_test_fails_and_says_where_it_goes() {
    let mock = Mock::component("empty", "div", || div().into_any_element());
    mock.render().ok();
}
