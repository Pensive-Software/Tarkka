use super::*;

/// Writes `text` at `path` under `root`, making its folders.
fn write(root: &Path, path: &str, text: &str) -> PathBuf {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

/// [`above`] for `worktree`, leaving out what's above `root`, such as the user's own settings.
fn above_within(root: &Path, worktree: &Path) -> Above {
    let mut found = above(worktree);
    found.readable.retain(|path| path.starts_with(root));
    found.secret.retain(|secret| secret.path.starts_with(root));
    found
}

#[test]
fn settings_above_a_worktree_are_read_unless_they_may_hold_a_secret() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let plain = write(
        root,
        ".cargo/config.toml",
        "[build]\nrustflags = [\"-Ctarget-cpu=native\"]\n[source.crates-io]\nreplace-with = \"mirror\"\n[source.mirror]\nregistry = \"sparse+https://mirror.example/index/\"\n",
    );
    let token = write(
        root,
        "projects/.cargo/config",
        "[registries.mine]\nindex = \"https://example.com/index\"\ntoken = \"hunter2\"\n",
    );
    let worktree = root.join("projects/tarkka");
    // In the worktree, which a sandbox may read anyway.
    write(
        &worktree,
        ".cargo/config.toml",
        "[env]\nGITHUB_TOKEN = \"x\"\n",
    );
    assert_eq!(
        above_within(root, &worktree),
        Above {
            readable: vec![plain],
            secret: vec![Secret {
                path: token,
                why: "registries.mine.token".into(),
            }],
        }
    );
}

#[test]
fn what_may_be_a_secret_is_named_so_or_a_password_in_a_url() {
    let why = |text: &str| secret_in_table(&text.parse().unwrap(), "");
    assert_eq!(
        why("[env]\nNPM_TOKEN = \"x\""),
        Some("env.NPM_TOKEN".into())
    );
    assert_eq!(
        why("[env]\nDATABASE = \"postgres://me:hunter2@db/app\""),
        Some("env.DATABASE".into())
    );
    assert_eq!(
        why("[http]\nproxy = \"http://me:hunter2@proxy:8080\""),
        Some("http.proxy".into())
    );
    assert_eq!(
        why("[registry]\nglobal-credential-providers = [\"cargo:token\"]"),
        Some("registry.global-credential-providers".into())
    );
    assert_eq!(
        why("[registry]\nprivate-key = \"k3.secret.x\""),
        Some("registry.private-key".into())
    );
    assert_eq!(why("[http]\nproxy = \"http://proxy:8080\""), None);
    assert_eq!(why("[env]\nRUST_TEST_THREADS = \"1\""), None);
    assert_eq!(
        why(
            "[target.x86_64-unknown-linux-gnu]\nlinker = \"clang\"\nrustflags = [\"-Clink-arg=-fuse-ld=mold\"]"
        ),
        None
    );
}

#[test]
fn what_settings_include_is_checked_too() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let including = write(
        root,
        ".cargo/config.toml",
        "include = [\"linker.toml\", { path = \"tokens.toml\" }]\n",
    );
    let linker = write(root, ".cargo/linker.toml", "[build]\njobs = 4\n");
    let tokens = write(
        root,
        ".cargo/tokens.toml",
        "[registry]\ntoken = \"hunter2\"\n",
    );
    let unreadable = write(root, "projects/.cargo/config.toml", "this isn't [toml");
    let worktree = root.join("projects/tarkka");
    fs::create_dir_all(&worktree).unwrap();
    let found = above_within(root, &worktree);
    assert_eq!(found.readable, [including, linker]);
    assert_eq!(
        found.secret,
        [
            Secret {
                path: unreadable,
                why: "Tarkka couldn't understand it to check".into(),
            },
            Secret {
                path: tokens,
                why: "registry.token".into(),
            },
        ]
    );
}
