use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::Window;

#[gpui::test]
fn trust_repository_trusts_it_and_the_dialog_closes(cx: &mut TestAppContext) {
    let mut window = Window::open_untrusted(TARKKA, cx);
    assert!(window.shows("trust-repository"));
    window.click("trust-repository");
    assert!(!window.shows("trust-repository"));
    assert!(!window.shows("restricted"));
}
