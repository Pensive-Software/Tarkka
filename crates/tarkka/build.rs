//! Embeds the app icon in the Windows exe, where GPUI loads it as every window's icon, along with
//! the version.

use std::env;

use embed_resource::{CompilationResult, ParamsMacrosAndIncludeDirs};

const RESOURCES: &str = "resources/windows";

fn main() {
    println!("cargo::rerun-if-changed={RESOURCES}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let numbers = ["MAJOR", "MINOR", "PATCH"].map(|part| {
        env::var(format!("CARGO_PKG_VERSION_{part}")).expect("Cargo sets the version's parts")
    });
    let macros = [
        format!("VERSION=\"{}\"", env!("CARGO_PKG_VERSION")),
        format!("VERSION_NUMBERS={},0", numbers.join(",")),
    ];
    let rc = format!("{RESOURCES}/tarkka.rc");
    match embed_resource::compile(rc, ParamsMacrosAndIncludeDirs(macros, [RESOURCES])) {
        CompilationResult::Ok => {}
        problem => panic!("couldn't embed the icon and version: {problem}"),
    }
}
