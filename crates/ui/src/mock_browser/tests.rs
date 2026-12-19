use gpui::{TestAppContext, VisualTestContext};

use super::*;

/// A window that shows what mock mode shows, as the root view does.
struct Host(MockMode);

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.render(window, cx)
    }
}

#[gpui::test]
fn leaving_a_mock_puts_back_the_settings_it_changed(cx: &mut TestAppContext) {
    // Every mock, the whole windows among them, since those change density and zoom.
    crate::test_support::allow_whole_window();
    crate::test_support::init(cx);
    let (host, cx) = cx.add_window_view(|window, cx| {
        let browser = cx.new(MockBrowser::new);
        Host(MockMode::new(browser, Subscription::new(|| {}), window, cx))
    });
    let source =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.global::<Settings>().source().into());
    let before: String = source(cx);
    for mock in crate::mocks() {
        let id = mock.id();
        host.update_in(cx, |host, window, cx| {
            host.0.show(mock, false, window, cx);
            cx.notify();
        });
        cx.run_until_parked();
        host.update(cx, |host, cx| {
            host.0.restore(cx);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(source(cx), before, "{id} left its settings behind");
    }
}
