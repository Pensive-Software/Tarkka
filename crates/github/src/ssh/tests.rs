use super::*;
use crate::test_support::only_program;

/// Asks the real `ssh`, with `config` in place of this machine's.
fn server(config: &str, host: &str) -> Option<String> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("config");
    std::fs::write(&path, config).unwrap();
    let script = format!(r#"exec ssh -F "{}" "$@""#, path.display());
    let (_folder, programs) = only_program("ssh", &script);
    Ssh::new(programs).server(host)
}

#[test]
fn a_host_leads_to_the_server_the_config_gives_it() {
    let config = "Host github.com-work\n  HostName GitHub.com\n";
    let work = server(config, "github.com-work");
    assert_eq!(work.as_deref(), Some("github.com"));
    let other = server(config, "git.example.com");
    assert_eq!(other.as_deref(), Some("git.example.com"));
}

#[test]
fn the_config_is_read_as_it_is_when_git_connects() {
    let config = "Match host work user git\n  HostName github.com\n";
    assert_eq!(server(config, "work").as_deref(), Some("github.com"));
}

#[test]
fn a_host_that_is_more_than_a_name_never_reaches_ssh() {
    let (_folder, programs) = only_program("ssh", "echo hostname github.com");
    let ssh = Ssh::new(programs);
    assert!(ssh.server("work").is_some());
    for host in [
        "",
        "-oproxycommand=touch",
        "$(touch x)",
        "a;touch",
        "a b",
        "a\nb",
        "%h",
    ] {
        assert_eq!(ssh.server(host), None, "{host:?}");
    }
}
