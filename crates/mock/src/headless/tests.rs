use gpui::{IntoElement, div};

use crate::Mock;

#[test]
#[should_panic(expected = "cargo mocks")]
fn a_render_in_a_test_fails_and_says_what_to_do_instead() {
    let mock = Mock::component("empty", "div", || div().into_any_element());
    mock.render().ok();
}
