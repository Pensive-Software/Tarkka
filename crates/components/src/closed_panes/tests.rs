use std::cell::Cell;

use gpui::{Context, ListAlignment, Render, TestAppContext, list, px};

use super::*;

const ROW: f32 = 20.;
const VIEW: f32 = 400.;
/// The rows of a conflict with 5000 lines on theirs and 2 on ours.
const TALL: Range<usize> = 10..5011;

/// The closed panes on a tall conflict nothing was taken in, which counts the cells it makes.
struct Tall {
    list: ListState,
    state: ClosedPanesState,
    made: Rc<Cell<usize>>,
}

impl Render for Tall {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let line = || div().h(px(ROW)).into_any_element();
        let conflict = ClosedConflict {
            rows: TALL,
            lines: [2, 0, TALL.len() - 1],
            result_bar: false,
            answers: [None; 3],
        };
        let made = self.made.clone();
        let cell = move |row: usize, pane: usize, _: &mut Window, _: &mut App| {
            made.set(made.get() + 1);
            let under = row.checked_sub(TALL.start).filter(|_| TALL.contains(&row));
            let shows = match (under, pane) {
                (None, _) | (Some(_), 2) => true,
                (Some(under), 0) => under <= 2,
                _ => false,
            };
            shows.then(line)
        };
        let rows = list(self.list.clone(), move |_, _, _| {
            ClosedPanes::measured_row([0, 1, 2].map(|_| Some(line()))).into_any_element()
        });
        let panes = ClosedPanes::new(self.list.clone(), self.state.clone(), vec![conflict], cell);
        div()
            .relative()
            .w(px(900.))
            .h(px(VIEW))
            .child(rows.size_full())
            .child(panes)
    }
}

#[gpui::test]
fn a_tall_conflict_costs_only_what_the_view_shows(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let made = Rc::new(Cell::new(0));
    let state = ClosedPanesState::default();
    let panes = ListState::new(5100, ListAlignment::Top, Pixels::ZERO);
    let (view, ref mut cx) = cx.add_window_view(|_, _| Tall {
        list: panes.clone(),
        state: state.clone(),
        made: made.clone(),
    });
    let in_view = (VIEW / ROW) as usize;
    // At the top of the file, inside the conflict, and past its end.
    for top in [0, 2500, 5005] {
        panes.scroll_to(gpui::ListOffset {
            item_ix: top,
            offset_in_item: Pixels::ZERO,
        });
        made.set(0);
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked_with_frame();
        let made = made.get();
        // Each pane shows a viewful, and a row all three stay level on takes three cells.
        let most = 9 * (in_view + 1);
        assert!(made > 0 && made <= most, "{made} cells at {top}");
        let [_, _, theirs] = state.rows();
        assert!(theirs.len() <= in_view + 1, "{theirs:?} at {top}");
    }
}
