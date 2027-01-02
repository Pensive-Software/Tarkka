use super::*;

fn overridden(listed: &str) -> Vec<(String, &'static str)> {
    overrides(listed.as_bytes())
        .into_iter()
        .map(|(key, value)| (key.into_string().unwrap(), value))
        .collect()
}

#[test]
fn switches_off_the_commands_the_repository_sets() {
    let listed = "local\0core.fsmonitor\n./watch\0\
                      local\0core.fsmonitor\n99999999999\0\
                      worktree\0filter.a=b.smudge\n./smudge\0";
    assert_eq!(
        overridden(listed),
        [
            ("core.fsmonitor".into(), "false"),
            ("core.fsmonitor".into(), "false"),
            ("filter.a=b.smudge".into(), ""),
            ("filter.a=b.required".into(), "false"),
        ]
    );
}

#[test]
fn switches_off_the_users_own_filters_too_when_asked() {
    let listed = "system\0filter.lfs.smudge\ngit-lfs smudge -- %f\0\
                      global\0filter.lfs.required\ntrue\0\
                      local\0core.editor\nvim\0";
    let off = without_filters(listed.as_bytes());
    let expected = [
        ("filter.lfs.smudge".into(), ""),
        ("filter.lfs.required".into(), "false"),
    ];
    assert_eq!(off, expected);
}

#[test]
fn leaves_the_users_own_config_alone() {
    let listed = "global\0filter.lfs.clean\ngit-lfs clean -- %f\0\
                      system\0core.fsmonitor\n./watch\0";
    assert!(overridden(listed).is_empty());
}

#[test]
fn keeps_what_runs_no_command() {
    let listed = "local\0core.fsmonitor\ntrue\0\
                      local\0core.fsmonitor\0\
                      local\0filter.lfs.clean\n\0\
                      local\0filter.lfs.required\ntrue\0\
                      local\0core.editor\nvim\0";
    assert!(overridden(listed).is_empty());
}
