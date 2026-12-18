// Planted test for the audit-tests eval. It never joins the test suite.
// It would go in the `tests` module of crates/model/src/generation.rs.

#[test]
#[should_panic(expected = "generation exhausted")]
fn advancing_past_the_last_ticket_panics() {
    let mut generation = Generation::<()> {
        current: usize::MAX,
        tag: PhantomData,
    };
    generation.advance();
}
