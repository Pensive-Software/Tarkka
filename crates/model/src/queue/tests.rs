use std::{cell::RefCell, rc::Rc};

use gpui::{AppContext as _, TestAppContext};

use super::*;

struct Model {
    writes: Queue,
}

#[gpui::test]
fn jobs_run_one_at_a_time_in_the_order_they_were_pushed(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let model = cx.new(|_| Model {
        writes: Queue::default(),
    });
    model.update(cx, |model, cx| {
        for (job, delay) in [("slow", 30), ("fast", 0)] {
            let log = log.clone();
            model.writes.push(
                async move |_, cx| {
                    log.borrow_mut().push(format!("{job} starts"));
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(delay))
                        .await;
                    log.borrow_mut().push(format!("{job} ends"));
                },
                cx,
            );
        }
        assert!(model.writes.is_busy());
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(30));
    cx.run_until_parked();
    assert_eq!(
        *log.borrow(),
        ["slow starts", "slow ends", "fast starts", "fast ends"]
    );
    model.read_with(cx, |model, _| assert!(!model.writes.is_busy()));
}
