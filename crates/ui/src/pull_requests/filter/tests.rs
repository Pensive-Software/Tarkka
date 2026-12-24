use model::fixtures::pull_requests::busy;

use super::*;

fn numbers(filter: &Filter) -> Vec<usize> {
    let pulls = busy();
    (pulls.open.iter())
        .filter(|pull| filter.matches(pull))
        .map(|pull| pull.number)
        .collect()
}

#[test]
fn search_finds_titles_authors_and_numbers() {
    let search = |text: &str| {
        numbers(&Filter {
            text: text.to_string().into(),
            ..Filter::default()
        })
    };
    assert_eq!(search("BUOY instead of the"), [889]);
    assert_eq!(search("#906"), [906]);
    assert!(search("leif").contains(&906));
}

#[test]
fn every_value_has_to_hold() {
    let filter = Filter::of([Value::State(State::Draft), Value::Author("leif".into())]);
    let pulls = busy();
    for number in numbers(&filter) {
        let pull = pulls.get(number).unwrap();
        assert!(pull.draft && pull.author == "leif", "#{number}");
    }
    assert!(numbers(&filter).contains(&906));
}

#[test]
fn a_base_finds_what_merges_into_it() {
    let base = Filter::of([Value::Base("ramp-scales".into())]);
    assert_eq!(numbers(&base), [904]);
}

#[test]
fn a_second_value_for_one_thing_replaces_the_first() {
    let mut filter = Filter::of([Value::State(State::Draft)]);
    filter.set(Value::State(State::Ready));
    assert_eq!(filter, Filter::of([Value::State(State::Ready)]));
    filter.clear(By::State);
    assert!(filter.is_empty());
}

#[test]
fn a_range_includes_its_start_and_not_its_end() {
    let size = Size { from: 3, to: 6 };
    assert!(size.holds(50) && size.holds(499));
    assert!(!size.holds(49) && !size.holds(500));
    assert!(Size::ANY.holds(0) && Size::ANY.holds(14_907));
}

#[test]
fn sizes_read_as_what_they_leave_out() {
    let label = |from, to| Size { from, to }.label();
    assert_eq!(label(0, 3), "Under 50 lines");
    assert_eq!(label(7, 10), "Over 1,000 lines");
    assert_eq!(label(3, 6), "50 to 500 lines");
}

#[test]
fn every_pull_request_is_in_one_step() {
    let pulls = busy();
    assert_eq!(sizes(&pulls.open).iter().sum::<usize>(), pulls.open.len());
}

#[test]
fn whoever_has_the_most_comes_first() {
    let first = |by| Value::choices(by, &busy().open).swap_remove(0);
    assert_eq!(first(By::Author), Value::Author("leif".into()));
    assert_eq!(first(By::Base), Value::Base("main".into()));
}

#[test]
fn an_unnamed_filter_says_what_it_filters_by() {
    let mut filter = Filter::of([
        Value::Folder("berths".into()),
        Value::State(State::Conflicts),
    ]);
    filter.text = "ramp".into();
    assert_eq!(filter.name(), "Conflicts, berths, ramp");
    assert_eq!(filter.icon(), IconName::Folder);
}

#[test]
fn a_search_is_found_in_text_whatever_its_capitals() {
    let mut filter = Filter::default();
    assert!(filter.found_in("Gate").is_empty());
    filter.text = " gate".into();
    assert_eq!(filter.found_in("Gates by the ÉGATE"), [0..4, 15..19]);
    filter.text = "éG".into();
    assert_eq!(filter.found_in("Égate by the ÉGATE"), [0..3, 14..17]);
}

#[test]
fn a_search_finds_a_word_that_lowers_differently_at_its_end() {
    let filter = Filter {
        text: "ΟΔΟΣ".into(),
        ..Filter::default()
    };
    assert_eq!(filter.found_in("ΟΔΟΣ ΟΔΟΣ"), [0..8, 9..17]);
}
