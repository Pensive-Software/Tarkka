use tempfile::TempDir;

use super::*;

/// A user's worktree, and a pull request's files, which start the same but for what's installed.
struct Fixture {
    root: TempDir,
    worktree: PathBuf,
    files: PathBuf,
}

impl Fixture {
    /// With each of `both`, a path and its text, in both.
    fn new(both: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let [worktree, files] = ["worktree", "checkouts/0"].map(|name| root.path().join(name));
        for folder in [&worktree, &files] {
            fs::create_dir_all(folder).unwrap();
            for (path, text) in both {
                write(folder, path, text);
            }
        }
        Self {
            root,
            worktree,
            files,
        }
    }

    /// Installs a package at `path` in the worktree.
    fn install(&self, path: &str) {
        write(&self.worktree, path, "{}");
    }

    /// Links `path` in the worktree to `target` in it, as package managers do.
    fn link(&self, path: &str, target: &str) {
        link_folder(&self.worktree.join(path), &self.worktree.join(target)).unwrap();
    }

    fn linked(&self) -> Packages {
        link(&self.files, &self.worktree).unwrap()
    }

    /// Where `path` in the pull request's files really is.
    fn real(&self, path: &str) -> Option<PathBuf> {
        self.files.join(path).canonicalize().ok()
    }

    fn in_worktree(&self, path: &str) -> Option<PathBuf> {
        Some(self.worktree.join(path).canonicalize().unwrap())
    }
}

fn write(folder: &Path, path: &str, text: &str) {
    let path = folder.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

const NEEDS_ONE: &str = r#"{"name": "app", "dependencies": {"one": "1"}}"#;
const ONE: &str = "node_modules/one/package.json";

#[test]
fn installed_packages_are_linked_while_the_pull_request_needs_the_same() {
    let fixture = Fixture::new(&[("package.json", NEEDS_ONE), ("yarn.lock", "one 1\n")]);
    // Git writes other line endings in the worktree, and what else is in a manifest doesn't matter.
    write(&fixture.worktree, "yarn.lock", "one 1\r\n");
    let renamed = NEEDS_ONE.replace("app", "renamed");
    write(&fixture.files, "package.json", &renamed);
    fixture.install(ONE);
    fixture.install("node_modules/@types/two/package.json");
    fixture.install("node_modules/.bin/tool/package.json");

    let packages = fixture.linked();
    assert!(packages.all_found);
    let modules = fixture.in_worktree("node_modules").unwrap();
    assert_eq!(packages.folders, [plain(&modules)]);
    for package in [ONE, "node_modules/@types/two/package.json"] {
        assert_eq!(fixture.real(package), fixture.in_worktree(package));
    }
    assert_eq!(fixture.real("node_modules/.bin"), None);

    // One it needs that isn't installed takes them all away again.
    let more = r#"{"dependencies": {"one": "1", "three": "3"}}"#;
    write(&fixture.files, "package.json", more);
    assert_eq!(fixture.linked(), Packages::default());
    assert_eq!(fixture.real("node_modules"), None);
    assert!(fixture.worktree.join(ONE).is_file());

    // So does another version of one it has.
    write(&fixture.files, "package.json", NEEDS_ONE);
    assert!(fixture.linked().all_found);
    write(&fixture.files, "yarn.lock", "one 1.1\n");
    assert_eq!(fixture.linked(), Packages::default());
}

#[test]
fn problems_are_only_the_pull_requests_when_what_it_needs_is_installed() {
    let fixture = Fixture::new(&[("package.json", NEEDS_ONE)]);
    assert!(!fixture.linked().all_found);
    fixture.install(ONE);
    assert!(fixture.linked().all_found);

    // One that needs none finds all it needs.
    assert!(Fixture::new(&[("main.ts", "")]).linked().all_found);
    let needs_none = Fixture::new(&[("package.json", "{}"), ("package-lock.json", "{}")]);
    assert!(needs_none.linked().all_found);
    // An example it adds that needs none changes nothing.
    write(&needs_none.files, "example/package.json", "{}");
    assert!(needs_none.linked().all_found);
    // One that can't be read might need anything.
    write(&needs_none.files, "example/package.json", "{");
    assert!(!needs_none.linked().all_found);
}

#[test]
fn a_repositorys_own_package_is_the_pull_requests() {
    let ours = r#"{"name": "ours", "exports": {".": {"types": "./dist/index.d.ts"}}}"#;
    let fixture = Fixture::new(&[
        ("package.json", r#"{"workspaces": ["packages/*"]}"#),
        ("packages/app/package.json", NEEDS_ONE),
        ("packages/ours/package.json", ours),
        ("packages/ours/src/index.ts", ""),
    ]);
    // As pnpm installs them.
    let kept = "node_modules/.pnpm/one@1/node_modules/one";
    fixture.install(&format!("{kept}/package.json"));
    fixture.link("packages/app/node_modules/one", kept);
    fixture.link("packages/app/node_modules/@me/ours", "packages/ours");

    let packages = fixture.linked();
    assert!(packages.all_found);
    assert_eq!(packages.folders.len(), 2, "{packages:?}");
    assert_eq!(
        fixture.real("packages/app/node_modules/one"),
        fixture.in_worktree(kept)
    );
    assert_eq!(
        fixture.real("packages/app/node_modules/@me/ours"),
        fixture.real("packages/ours")
    );

    // What the worktree built, the pull request's files don't have.
    write(&fixture.worktree, "packages/ours/dist/index.d.ts", "");
    assert!(!fixture.linked().all_found);
    write(&fixture.files, "packages/ours/dist/index.d.ts", "");
    assert!(fixture.linked().all_found);
}

#[test]
fn a_package_linked_from_elsewhere_is_left_out() {
    let fixture = Fixture::new(&[("package.json", NEEDS_ONE)]);
    write(fixture.root.path(), "elsewhere/package.json", "{}");
    fixture.link("node_modules/one", "../elsewhere");
    assert!(!fixture.linked().all_found);
    assert_eq!(fixture.real("node_modules/one"), None);
}

#[test]
fn worktrees_can_share_what_is_installed() {
    let fixture = Fixture::new(&[
        ("package.json", r#"{"dependencies": {"ours": "*"}}"#),
        ("packages/ours/package.json", r#"{"name": "ours"}"#),
    ]);
    let main = fixture.root.path().join("main");
    write(&main, "packages/ours/package.json", "{}");
    write(&main, ONE, "{}");
    link_folder(&main.join("node_modules/ours"), &main.join("packages/ours")).unwrap();
    fixture.link("node_modules", "../main/node_modules");
    let packages = fixture.linked();
    assert!(packages.all_found);
    assert_eq!(
        fixture.real("node_modules/one"),
        main.join("node_modules/one").canonicalize().ok()
    );
    assert_eq!(
        fixture.real("node_modules/ours"),
        fixture.real("packages/ours")
    );
}

/// A pull request could add one to have its own packages read.
#[test]
fn a_pull_requests_own_node_modules_is_left_as_it_is() {
    let fixture = Fixture::new(&[("package.json", NEEDS_ONE)]);
    fixture.install(ONE);
    write(&fixture.files, "node_modules/one/index.d.ts", "its own");
    assert!(!fixture.linked().all_found);
    assert_eq!(fixture.real(ONE), None);
    assert!(fixture.files.join("node_modules/one/index.d.ts").is_file());
}
