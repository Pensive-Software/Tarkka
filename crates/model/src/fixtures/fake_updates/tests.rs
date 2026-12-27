use super::*;

crate::updates_contract!(keeps_the_updates_contract, |check| {
    check(&|releases| Box::new(FakeUpdates::with(releases.to_vec())));
});
