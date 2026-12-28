use super::*;
#[cfg(unix)]
use crate::test_support::{only_program, write_program};

/// What a `Cli` says once `gh` is the shell script `script`.
#[cfg(unix)]
fn asking(script: &str) -> Result<String> {
    let (_folder, programs) = only_program("gh", script);
    Cli::new(programs).token()
}

/// What `gh` 2.4.0 does, the one Ubuntu 22.04 installs.
#[cfg(unix)]
const TOO_OLD: &str = r#"echo 'unknown command "token" for "gh auth"' >&2; exit 1"#;

#[cfg(unix)]
#[test]
fn gh_gives_the_token_it_signed_in_with() {
    let script = r#"[ "$*" = "auth token --hostname github.com" ] && echo a-token"#;
    assert_eq!(asking(script).unwrap(), "a-token");
}

#[cfg(unix)]
#[test]
fn a_gh_nobody_signed_in_with_has_no_token() {
    let error = asking("echo 'no oauth token found' >&2; exit 1").unwrap_err();
    let cli = ForgeCli::Installed;
    assert_eq!(error.downcast_ref(), Some(&ForgeProblem::NoToken { cli }));
}

#[cfg(unix)]
#[test]
fn a_gh_too_old_to_give_its_token_asks_for_an_update_instead_of_a_sign_in() {
    let error = asking(TOO_OLD).unwrap_err().downcast().unwrap();
    let ForgeProblem::NoToken { cli } = error else {
        panic!("{error:?}");
    };
    assert!(matches!(cli, ForgeCli::Outdated { update: None, .. }));
}

#[cfg(unix)]
#[test]
fn homebrew_updates_only_the_gh_it_installed() {
    let brew = tempfile::tempdir().unwrap();
    let [bin, cellar] = ["bin", "Cellar/gh/2.4.0/bin"].map(|folder| brew.path().join(folder));
    for folder in [&bin, &cellar] {
        std::fs::create_dir_all(folder).unwrap();
    }
    write_program(&cellar.join("gh"), TOO_OLD);
    std::os::unix::fs::symlink(cellar.join("gh"), bin.join("gh")).unwrap();
    assert_eq!(update_command(&bin.join("gh")), Some("brew upgrade gh"));

    let own = bin.join("gh-from-its-site");
    write_program(&own, TOO_OLD);
    assert_eq!(update_command(&own), None);
}

#[test]
fn without_gh_it_says_so() {
    let error = Cli::new(Programs::default()).token();
    let error = error.unwrap_err().downcast().unwrap();
    let ForgeProblem::NoToken { cli } = error else {
        panic!("{error:?}");
    };
    assert!(matches!(cli, ForgeCli::Missing { .. }));
}
