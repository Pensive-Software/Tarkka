use gpui::{Context, TestAppContext};

use super::*;

struct Table(RowBounds);

impl Render for Table {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let saved = |name: &'static str| RunRow::Saved {
            name: name.into(),
            command: "cargo run".into(),
        };
        RunTable::new("runs", vec![saved("tarkka"), saved("demo"), saved("mocks")])
            .track(1, self.0.clone())
    }
}

#[gpui::test]
fn a_tracked_row_keeps_its_own_bounds(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let tracked = RowBounds::default();
    let (_, cx) = cx.add_window_view(|_, _| Table(tracked.clone()));
    cx.run_until_parked();
    assert_eq!(tracked.get(), cx.debug_bounds("run-row-1"));
}
