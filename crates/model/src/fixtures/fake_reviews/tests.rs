use super::*;

crate::reviews_contract!(keeps_the_reviews_contract, |check| {
    check(&FakeReviews::default());
});
