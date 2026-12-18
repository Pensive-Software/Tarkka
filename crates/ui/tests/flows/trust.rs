use gpui::TestAppContext;
use model::fixtures::TARKKA;

use crate::driver::App;

#[gpui::test]
fn trust_repository_trusts_it_and_the_dialog_closes(cx: &mut TestAppContext) {
    let mut app = App::new(cx);
    let mut window = app.open(TARKKA);
    app.trust_none();
    assert!(window.shows("trust-repository"));
    window.click("trust-repository");
    assert!(!window.shows("trust-repository"));
    assert!(!window.shows("restricted"));
}
