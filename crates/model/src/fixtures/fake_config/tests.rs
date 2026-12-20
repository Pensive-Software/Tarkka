use super::*;

crate::config_contract!(keeps_the_config_contract, |check| {
    check(&FakeConfig::default());
});
