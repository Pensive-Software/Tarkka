use std::path::Path;

use super::*;
use crate::fixtures::{FakeGit, TARKKA_ROOT};

/// What's read from `package`, beside an empty file at each of `lockfiles`.
fn read(package: &str, lockfiles: &[&str]) -> PackageFile {
    let (git, root) = (FakeGit::default(), Path::new(TARKKA_ROOT));
    let write = |path: &str, text: &str| git.write_file(root, Path::new(path), text.as_bytes());
    write(PACKAGE_FILE, package).unwrap();
    for lockfile in lockfiles {
        write(lockfile, "").unwrap();
    }
    PackageFile::read_in(&git, root).unwrap()
}

fn commands(package: &str, lockfiles: &[&str]) -> Vec<String> {
    let read = read(package, lockfiles);
    let commands = read.scripts().iter().map(|script| script.command.clone());
    commands.collect()
}

#[test]
fn lists_scripts_in_the_files_order_and_skips_what_isnt_text() {
    let package = r#"{ "version": 3, "scripts": { "test": "vitest", "odd": 4, "build": "tsc" } }"#;
    assert_eq!(commands(package, &[]), ["npm run test", "npm run build"]);
    assert_eq!(read(package, &[]).scripts()[0].does(), "vitest");
}

#[test]
fn the_field_picks_the_package_manager_then_the_lockfile_then_npm() {
    let field =
        |field: &str| format!(r#"{{ "packageManager": {field}, "scripts": {{ "dev": "vite" }} }}"#);
    let yarn = ["yarn.lock"];
    assert_eq!(
        commands(&field(r#""pnpm@9.1.0+sha512.a1b2""#), &yarn),
        ["pnpm run dev"]
    );
    assert_eq!(commands(&field(r#""other@1""#), &yarn), ["yarn run dev"]);
    assert_eq!(commands(&field("9"), &yarn), ["yarn run dev"]);
    let both = ["package-lock.json", "pnpm-lock.yaml"];
    assert_eq!(commands(&field("null"), &both), ["pnpm run dev"]);
    assert_eq!(commands(&field("null"), &[]), ["npm run dev"]);
}

#[test]
fn json_of_another_shape_has_no_scripts_and_the_rest_isnt_json() {
    for package in ["[]", "null", r#"{ "scripts": ["dev"] }"#, "{}"] {
        let read = read(package, &[]);
        assert!(matches!(read, PackageFile::Read { .. }), "{package}");
        assert!(read.scripts().is_empty(), "{package}");
    }
    for package in ["", "{ \"scripts\": {", "{ // comment\n }"] {
        assert_eq!(read(package, &[]), PackageFile::Invalid, "{package}");
    }
    assert_ne!(read("\u{feff}{}", &[]), PackageFile::Invalid);
}

#[cfg(not(windows))]
#[test]
fn a_name_reaches_the_shell_as_one_word() {
    let package = r#"{ "scripts": { "test:e2e": "", "it's $HOME; ls": "" } }"#;
    assert_eq!(
        commands(package, &[]),
        ["npm run test:e2e", r"npm run 'it'\''s $HOME; ls'"]
    );
}
