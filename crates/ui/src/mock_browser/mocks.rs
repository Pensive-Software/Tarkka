use gpui::{AnyView, App, Context, Window};
use mock::Mock;
use model::fixtures::TARKKA;

use super::MockBrowser;
use crate::{mock_window, root::Tarkka};

/// The tarkka project's window after Ctrl Shift M, set up by `setup`.
fn browsing(
    setup: fn(&mut Tarkka, &mut Window, &mut Context<Tarkka>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let tarkka = mock_window::tarkka(Some(TARKKA), window, cx);
    tarkka.update(cx, |tarkka, cx| {
        tarkka.view_mocks(window, cx);
        setup(tarkka, window, cx);
    });
    tarkka.into()
}

fn browser(
    tarkka: &Tarkka,
    cx: &mut App,
    update: impl FnOnce(&mut MockBrowser, &mut Context<MockBrowser>),
) {
    if let Some(browser) = tarkka.mock_browser() {
        browser.update(cx, update);
    }
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::fixed("mock_browser", "browsing", |window, cx| {
            browsing(
                |tarkka, _, cx| {
                    browser(tarkka, cx, |browser, cx| {
                        browser.select_subject("project", cx)
                    })
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("mock_browser", "filtered", |window, cx| {
            browsing(
                |tarkka, _, cx| browser(tarkka, cx, |browser, cx| browser.set_filter("staged", cx)),
                window,
                cx,
            )
        }),
        mock_window::fixed("mock_browser", "component_open", |window, cx| {
            browsing(
                |tarkka, window, cx| {
                    let tooltip = components::mocks()
                        .into_iter()
                        .find(|mock| mock.subject == "tooltip");
                    if let Some(tooltip) = tooltip {
                        browser(tarkka, cx, |browser, cx| {
                            browser.select_mock(&tooltip.id(), cx)
                        });
                        tarkka.open_mock(tooltip, true, window, cx);
                    }
                },
                window,
                cx,
            )
        }),
    ]
}
