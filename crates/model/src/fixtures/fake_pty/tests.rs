use super::*;
use crate::fixtures::contract::pty::Sample;

crate::pty_contract!(keeps_the_contract, |check| {
    let sample = Sample {
        folder: Path::new(TARKKA_ROOT),
        pwd: "pwd",
        size: Some("stty size"),
    };
    check(&FakePty::default(), &sample);
});
