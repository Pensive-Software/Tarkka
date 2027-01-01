use super::*;
use crate::fixtures::{TARKKA_ROOT, contract::language_server::Sample};

crate::language_server_contract!(keeps_the_contract, |check| {
    let sample = Sample {
        worktree: Path::new(TARKKA_ROOT),
        provider: FAKE_SERVER,
        path: Path::new("src/main.rs"),
        text: SAMPLE,
        edited: &SAMPLE.replace("Hi", "Hello"),
        library: Some((Path::new("src/Main.java"), "Object name;")),
    };
    check(&FakeLanguageServers, &sample);
});

const SAMPLE: &str = "/// Greets someone.\nfn greet(name: &str) -> String {\n    let line = format!(\"Hi {name}\");\n    todo!()\n}\n\nfn main() {\n    greet(nme);\n}\n";
