use super::*;

crate::recent_contract!(keeps_the_recent_contract, |check| {
    check(&FakeRecent::default(), ["/a".as_ref(), "/b".as_ref()]);
});
