use model::fixtures::pull_requests::busy;

use super::*;

#[test]
fn the_first_to_merge_is_the_first_in_its_stack() {
    let pulls = busy();
    let place = |number| {
        let stack = pulls.stack(number).expect("it's stacked");
        let pulls = &pulls;
        Stacked {
            pulls,
            stack,
            number,
        }
        .place()
    };
    assert_eq!(
        [884, 891, 899, 906].map(place),
        ["1/4", "2/4", "3/4", "4/4"]
    );
}
