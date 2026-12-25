use super::*;
use crate::fixtures::contract::pty::Sample;

crate::pty_contract!(keeps_the_contract, |check| {
    let pty = FakePty::default();
    let deleted = Path::new(HARBOR_ROOT);
    pty.delete_worktree(deleted);
    let sample = Sample {
        folder: Path::new(TARKKA_ROOT),
        deleted,
        pwd: "pwd",
        size: Some("stty size"),
    };
    check(&pty, &sample);
});
