use std::{
    path::PathBuf,
    process::Command,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use model::{
    Commit, FileChange, FileKey, FileOrigin, FileStatus, History, InProgress, LeftBy, Source,
    Staging, Tracking, Version,
    fixtures::{
        BranchCommit,
        contract::git as contract,
        states::{State, Step},
    },
};
use tempfile::TempDir;

use super::*;

/// A repository in a temporary folder, built with Git's own commands.
struct Repo {
    dir: TempDir,
}

impl Repo {
    fn new() -> Self {
        let repo = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(repo.path()).unwrap();
        fs::write(repo.dir.path().join("gitconfig"), "").unwrap();
        repo.run(&["init", "-q", "--initial-branch=main"]);
        // The backend reads this machine's config, and Git for Windows turns on CRLF
        // checkouts system-wide. The repository's own setting wins.
        repo.run(&["config", "core.autocrlf", "false"]);
        // The backend's own commits need a name, and must not wait on a signing prompt.
        repo.run(&["config", "user.name", "Tarkka"]);
        repo.run(&["config", "user.email", "tarkka@example.com"]);
        repo.run(&["config", "commit.gpgsign", "false"]);
        repo
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("main")
    }

    /// Git in the main worktree, set up as Tarkka runs it but ignoring this machine's config.
    fn command(&self) -> Command {
        let mut command = GitCli::from_env()
            .at(&self.path(), Trust::Trusted)
            .and_then(|git| git.command())
            .unwrap();
        command
            .env("GIT_CONFIG_GLOBAL", self.dir.path().join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Tarkka")
            .env("GIT_AUTHOR_EMAIL", "tarkka@example.com")
            .env("GIT_COMMITTER_NAME", "Tarkka")
            .env("GIT_COMMITTER_EMAIL", "tarkka@example.com");
        command
    }

    fn run(&self, args: &[&str]) {
        check(self.command().args(args));
    }

    fn commit(&self, seconds: u64) {
        fs::write(self.path().join("file"), seconds.to_string()).unwrap();
        self.run(&["add", "file"]);
        self.run_at(
            seconds,
            &["commit", "-q", "-m", &format!("{seconds} +0000")],
        );
    }

    /// Runs Git with the clock at `seconds` for the commit it makes.
    fn run_at(&self, seconds: u64, args: &[&str]) {
        let date = format!("{seconds} +0000");
        check(
            self.command()
                .args(args)
                .env("GIT_AUTHOR_DATE", &date)
                .env("GIT_COMMITTER_DATE", &date),
        );
    }

    fn read(&self) -> Repository {
        GitCli::from_env()
            .repository(&self.path(), Trust::Trusted)
            .unwrap()
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        let path = self.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// Adds `count` empty commits to main at once. `parents` lists what each merges, if anything.
    fn add_commits(&self, count: usize, parents: &str) {
        let mut commits = String::new();
        for mark in 1..=count {
            let from = match mark {
                1 => "refs/heads/main^0".to_owned(),
                _ => format!(":{}", mark - 1),
            };
            commits += &format!(
                "commit refs/heads/main\nmark :{mark}\ncommitter Tarkka <tarkka@example.com> \
                 4000000000 +0000\ndata 5\nadded\nfrom {from}\n{parents}\n"
            );
        }
        let stream = self.dir.path().join("commits");
        fs::write(&stream, commits).unwrap();
        let stream = fs::File::open(stream).unwrap();
        check(
            (self.command())
                .args(["fast-import", "--quiet"])
                .stdin(stream),
        );
    }

    fn commit_all(&self, message: &str) {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-q", "-m", message]);
    }

    fn commit_all_empty(&self, message: &str) {
        self.run(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    fn changes(&self) -> Changes {
        GitCli::from_env()
            .changes(&self.path(), Trust::Trusted, Earlier::up_to(0), None)
            .unwrap()
    }

    fn files_in(&self, commit: &str) -> Arc<[FileChange]> {
        let read = GitCli::from_env().commit_changes(&self.path(), Trust::Trusted, commit);
        read.unwrap().files
    }

    fn changes_from(&self, base: &str) -> Changes {
        GitCli::from_env()
            .changes(&self.path(), Trust::Trusted, Earlier::up_to(0), Some(base))
            .unwrap()
    }

    fn versions(&self, key: &FileKey, renamed_from: Option<&Path>) -> FileVersions {
        self.try_versions(Trust::Trusted, key, renamed_from)
            .unwrap()
    }

    fn try_versions(
        &self,
        trust: Trust,
        key: &FileKey,
        renamed_from: Option<&Path>,
    ) -> Result<FileVersions> {
        let file = ChangedFile {
            path: key.path.clone(),
            renamed_from: renamed_from.map(Path::to_path_buf),
        };
        GitCli::from_env()
            .versions(&self.path(), trust, &key.source, &[file])?
            .remove(0)
    }

    fn versions_of(&self, paths: &[&str]) -> Vec<Result<FileVersions>> {
        let files: Vec<_> = (paths.iter())
            .map(|path| ChangedFile {
                path: path.into(),
                renamed_from: None,
            })
            .collect();
        GitCli::from_env()
            .versions(&self.path(), Trust::Trusted, &Source::Uncommitted, &files)
            .unwrap()
    }

    fn set_staged(&self, paths: &[PathBuf], staged: bool) -> Result<()> {
        GitCli::from_env().set_staged(&self.path(), Trust::Trusted, paths, staged)
    }

    /// Whether Git counts `branch` as merged into the branch checked out.
    fn merged(&self, branch: &str) -> bool {
        let mut merged = self.command();
        merged.args(["branch", "--merged", "HEAD"]);
        let merged = String::from_utf8(merged.output().unwrap().stdout).unwrap();
        merged.lines().any(|line| line.trim() == branch)
    }

    fn rev_parse(&self, rev: &str) -> String {
        let sha = GitCli::from_env()
            .at(&self.path(), Trust::Trusted)
            .and_then(|git| git.git(&["rev-parse", rev]));
        String::from_utf8(sha.unwrap()).unwrap().trim().to_owned()
    }

    /// Where Git keeps the object `rev` names, made writable. Git writes objects read-only, and
    /// Windows won't delete a read-only file.
    fn writable_object(&self, rev: &str) -> PathBuf {
        let id = self.rev_parse(rev);
        let object = self.path().join(".git/objects").join(&id[..2]);
        let object = object.join(&id[2..]);
        let mut permissions = fs::metadata(&object).unwrap().permissions();
        #[expect(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&object, permissions).unwrap();
        object
    }

    /// Every read the backend makes of the main worktree, returning the changes and the
    /// versions of `file`.
    fn read_all(&self, trust: Trust) -> (Changes, FileVersions) {
        let (cli, path) = (GitCli::from_env(), self.path());
        cli.repository(&path, trust).unwrap();
        cli.files(&path, trust).unwrap();
        let versions = self.try_versions(trust, &uncommitted("file"), None);
        (
            cli.changes(&path, trust, Earlier::up_to(0), None).unwrap(),
            versions.unwrap(),
        )
    }

    /// Whether a planted command left the file `name` next to the worktree.
    fn ran(&self, name: &str) -> bool {
        self.dir.path().join(name).exists()
    }
}

fn uncommitted(path: &str) -> FileKey {
    FileKey {
        source: Source::Uncommitted,
        path: path.into(),
    }
}

fn check(command: &mut Command) {
    let status = command.status().unwrap();
    assert!(status.success(), "{command:?}");
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &target),
            false => drop(fs::copy(entry.path(), target).unwrap()),
        }
    }
}

#[test]
fn a_clone_has_no_trust_key_but_a_copy_keeps_it() {
    let repo = Repo::new();
    repo.commit(1_000_000_000);
    let git = GitCli::from_env();
    let key = git.make_trust_key(&repo.path(), Trust::Restricted).unwrap();
    assert_eq!(repo.read().trust_key, Some(key.clone()));

    let clone = repo.dir.path().join("clone");
    repo.run(&["clone", "-q", ".", clone.to_str().unwrap()]);
    let cloned = git.repository(&clone, Trust::Restricted).unwrap();
    assert_eq!(cloned.trust_key, None);

    let copy = repo.dir.path().join("copy");
    copy_folder(&repo.path(), &copy);
    let copied = git.repository(&copy, Trust::Restricted).unwrap();
    assert_eq!(copied.trust_key, Some(key));
}

#[test]
fn lists_branches_with_their_last_commit() {
    let repo = Repo::new();
    repo.commit(1_000_000_000);
    repo.run(&["branch", "old"]);
    repo.commit(1_100_000_000);
    let mut branches: Vec<_> = repo
        .read()
        .branches
        .into_iter()
        .map(|branch| (branch.name.to_string(), branch.last_commit))
        .collect();
    branches.sort();
    assert_eq!(
        branches,
        [
            ("main".to_string(), at(1_100_000_000)),
            ("old".to_string(), at(1_000_000_000))
        ]
    );
}

#[test]
fn a_branch_compares_with_its_upstream() {
    let repo = Repo::new();
    repo.commit(1_000_000_000);
    repo.run(&["config", "remote.origin.url", "../remote.git"]);
    let refspec = "+refs/heads/*:refs/remotes/origin/*";
    repo.run(&["config", "remote.origin.fetch", refspec]);
    repo.run(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.run(&["update-ref", "refs/remotes/origin/gone", "HEAD"]);
    for (branch, upstream) in [("main", "main"), ("behind", "main"), ("gone", "gone")] {
        if branch != "main" {
            repo.run(&["branch", branch]);
        }
        repo.run(&["config", &format!("branch.{branch}.remote"), "origin"]);
        let merge = format!("refs/heads/{upstream}");
        repo.run(&["config", &format!("branch.{branch}.merge"), &merge]);
    }
    repo.run(&["branch", "local"]);
    repo.run(&["update-ref", "-d", "refs/remotes/origin/gone"]);
    repo.commit(1_000_000_100);
    repo.run(&["checkout", "-q", "--detach", "HEAD~1"]);
    repo.commit(1_000_000_200);
    repo.commit(1_000_000_300);
    let ahead = repo.rev_parse("HEAD");
    repo.run(&["checkout", "-q", "main"]);
    repo.run(&["update-ref", "refs/remotes/origin/main", &ahead]);

    let mut branches: Vec<_> = repo
        .read()
        .branches
        .into_iter()
        .map(|branch| (branch.name.to_string(), branch.upstream))
        .collect();
    branches.sort_by(|a, b| a.0.cmp(&b.0));
    let counts = |ahead, behind| Some(Tracking::Counts { ahead, behind });
    assert_eq!(
        branches,
        [
            ("behind".to_string(), counts(0, 2)),
            ("gone".to_string(), Some(Tracking::Gone)),
            ("local".to_string(), None),
            ("main".to_string(), counts(1, 2)),
        ]
    );
}

#[test]
fn a_remote_branch_belongs_to_the_longest_remote_name_that_starts_it() {
    let repo = Repo::new();
    repo.commit_all_empty("on main");
    for remote in ["team", "team/mirror"] {
        repo.run(&["config", &format!("remote.{remote}.url"), "../remote.git"]);
    }
    for name in ["team/fix", "team/mirror/fix/crash", "gone/fix"] {
        repo.run(&["update-ref", &format!("refs/remotes/{name}"), "HEAD"]);
    }
    let mut remote: Vec<_> = repo
        .read()
        .remote_branches
        .iter()
        .map(|it| (it.remote().to_string(), it.name().to_string()))
        .collect();
    remote.sort();
    let split = |remote: &str, name: &str| (remote.to_string(), name.to_string());
    assert_eq!(
        remote,
        [split("team", "fix"), split("team/mirror", "fix/crash")]
    );
}

#[test]
fn a_worktree_tracks_a_remote_branch_only_when_asked() {
    let repo = Repo::new();
    repo.commit_all_empty("on main");
    repo.run(&["config", "remote.origin.url", "../remote.git"]);
    repo.run(&[
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    repo.run(&["update-ref", "refs/remotes/origin/feat", "HEAD"]);
    let upstream = |branch: &str| {
        let output = repo
            .command()
            .args([
                "rev-parse",
                "--abbrev-ref",
                &format!("{branch}@{{upstream}}"),
            ])
            .output()
            .unwrap();
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).unwrap().trim().to_owned())
    };

    let add = |name: &str, checkout: Checkout| {
        let folder = repo.dir.path().join(name);
        GitCli::from_env()
            .add_worktree(&repo.path(), Trust::Trusted, &folder, &checkout)
            .unwrap();
    };
    add(
        "feat",
        Checkout::Track {
            branch: "feat".into(),
            upstream: "origin/feat".into(),
        },
    );
    add(
        "other",
        Checkout::NewFrom {
            branch: "other".into(),
            start: "origin/feat".into(),
        },
    );
    assert_eq!(upstream("feat").as_deref(), Some("origin/feat"));
    assert_eq!(upstream("other"), None);
}

/// Windows needs a privilege to make a symlink.
#[cfg(unix)]
#[test]
fn a_worktree_added_through_a_symlink_is_where_git_lists_it() {
    let repo = Repo::new();
    repo.commit_all_empty("on main");
    let real = repo.dir.path().join("real");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, repo.dir.path().join("link")).unwrap();
    let folder = repo.dir.path().join("link/feat");
    let added = GitCli::from_env()
        .add_worktree(
            &repo.path(),
            Trust::Trusted,
            &folder,
            &Checkout::New("feat".into()),
        )
        .unwrap();
    assert_eq!(repo.read().checked_out("feat"), Some(added.as_path()));
}

/// Windows needs a privilege to make a symlink.
#[cfg(unix)]
#[test]
fn a_folder_opened_through_a_symlink_is_in_the_worktree_it_leads_to() {
    let repo = Repo::new();
    repo.commit_all_empty("on main");
    repo.run(&["worktree", "add", "-q", "../code/feat"]);
    let at = |path: &str| repo.dir.path().join(path);
    fs::create_dir(at("code/feat/src")).unwrap();
    std::os::unix::fs::symlink(at("code/feat"), at("to worktree")).unwrap();
    std::os::unix::fs::symlink(at("code"), at("to parent")).unwrap();
    let repository = repo.read();
    let feat = repository.checked_out("feat").unwrap();
    for opened in ["to worktree", "to parent/feat", "to parent/feat/src"] {
        let found = GitCli::from_env().worktree_at(&repository, &at(opened));
        assert_eq!(found, feat, "{opened}");
    }
}

/// Windows needs a privilege to make a symlink.
#[cfg(unix)]
#[test]
fn a_link_to_a_folder_reads_the_same_from_the_disk_as_from_a_commit() {
    let repo = Repo::new();
    repo.write("folder/file", "text\n");
    std::os::unix::fs::symlink("folder", repo.path().join("link")).unwrap();
    repo.commit_all("first");
    let versions = repo.versions(&uncommitted("link"), None);
    assert_eq!(versions.old, Version::Text("folder".into()));
    assert_eq!(versions.new, versions.old);
}

#[test]
fn a_merge_marks_the_files_it_brought_in_and_no_others() {
    let repo = Repo::new();
    let lines = |first: &str| format!("{first}\n{}", "same\n".repeat(30));
    for path in ["changed", "conflicted", "moved here", "moved there", "own"] {
        repo.write(path, lines(path));
    }
    repo.write("deleted", "deleted\n");
    repo.write("alike", "alike\n");
    repo.commit_all("first");
    repo.run(&["checkout", "-q", "-b", "side"]);
    for path in ["changed", "conflicted", "moved here"] {
        repo.write(path, lines("side"));
    }
    repo.write("added", "added\n");
    repo.write("alike", "both\n");
    repo.run(&["rm", "-q", "deleted"]);
    repo.run(&["mv", "moved there", "moved"]);
    repo.commit_all("on side");
    repo.run(&["checkout", "-q", "main"]);
    repo.write("conflicted", lines("main"));
    repo.write("alike", "both\n");
    repo.run(&["mv", "moved here", "elsewhere"]);
    repo.commit_all("on main");
    let cli = GitCli::from_env();
    let merged = cli.merge(&repo.path(), Trust::Trusted, "side").unwrap();
    assert_eq!(merged, Merged::Conflicted);
    let own = ["own", "alike"];
    for path in own {
        repo.write(path, "edited since\n");
    }
    repo.set_staged(&own.map(PathBuf::from), true).unwrap();

    let changes = repo.changes();
    let brought_in = changes
        .uncommitted
        .iter()
        .filter(|file| file.merged_in.is_some());
    let brought_in: Vec<_> = brought_in
        .map(|file| file.path.display().to_string())
        .collect();
    assert_eq!(
        brought_in,
        ["added", "changed", "deleted", "elsewhere", "moved"]
    );
}

/// Git has no commit to compare the branches with, and the changes still read.
#[test]
fn a_merge_of_an_unrelated_branch_marks_nothing() {
    let repo = Repo::new();
    repo.write("a.rs", "main\n");
    repo.commit_all("first");
    repo.run(&["checkout", "-q", "--orphan", "side"]);
    repo.write("b.rs", "side\n");
    repo.commit_all("on side");
    repo.run(&["checkout", "-q", "main"]);
    repo.run(&[
        "merge",
        "-q",
        "--no-commit",
        "--allow-unrelated-histories",
        "side",
    ]);
    let changes = repo.changes();
    assert!(changes.merging().is_some());
    assert_eq!(changes.uncommitted[0].merged_in, None);
}

/// A file one side changed and the other deleted is kept by staging it, or deleted, edits and
/// all, either of which resolves the conflict.
#[test]
fn a_file_deleted_on_one_side_is_kept_or_deleted() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("first");
    repo.run(&["checkout", "-q", "-b", "side"]);
    repo.run(&["rm", "-q", "a.rs"]);
    repo.commit_all("delete on side");
    repo.run(&["checkout", "-q", "main"]);
    repo.write("a.rs", "main\n");
    repo.commit_all("on main");
    let (cli, path) = (GitCli::from_env(), repo.path());
    let merge = || cli.merge(&path, Trust::Trusted, "side").unwrap();
    let a = Path::new("a.rs");

    assert_eq!(merge(), Merged::Conflicted);
    let sides = cli.conflict_sides(&path, Trust::Trusted, a).unwrap();
    assert_eq!(sides.ours, Version::Text("main\n".into()));
    assert_eq!(sides.theirs, Version::Missing);
    repo.set_staged(&[a.to_path_buf()], true).unwrap();
    assert_eq!(repo.changes().conflicted_count(), 0);
    assert!(path.join(a).exists());
    cli.abort_merge(&path, Trust::Trusted).unwrap();

    assert_eq!(merge(), Merged::Conflicted);
    repo.write("a.rs", "edited\n");
    cli.delete_file(&path, Trust::Trusted, a).unwrap();
    let changes = repo.changes();
    assert_eq!(changes.conflicted_count(), 0);
    let file = changes.file(a).unwrap();
    assert_eq!(
        (file.status(), file.staging()),
        (FileStatus::Deleted, Staging::Staged)
    );
    assert!(!path.join(a).exists());
}

#[test]
fn conflict_sides_read_a_nested_spaced_path_and_fail_for_a_clean_file() {
    let repo = Repo::new();
    let file = "src/a b.rs";
    repo.write(file, "a\n");
    repo.write("other.rs", "other\n");
    repo.commit_all("first");
    repo.run(&["checkout", "-q", "-b", "side"]);
    repo.run(&["rm", "-q", file]);
    repo.commit_all("on side");
    repo.run(&["checkout", "-q", "main"]);
    repo.write(file, "main\n");
    repo.commit_all("on main");
    let (cli, path) = (GitCli::from_env(), repo.path());
    assert_eq!(
        cli.merge(&path, Trust::Trusted, "side").unwrap(),
        Merged::Conflicted
    );

    let sides = cli.conflict_sides(&path, Trust::Trusted, Path::new(file));
    let sides = sides.unwrap();
    assert_eq!(sides.base, Version::Text("a\n".into()));
    assert_eq!(sides.ours, Version::Text("main\n".into()));
    assert_eq!(sides.theirs, Version::Missing);
    let clean = cli.conflict_sides(&path, Trust::Trusted, Path::new("other.rs"));
    assert!(clean.is_err());
}

#[cfg(unix)]
#[test]
fn a_merge_a_hook_refuses_fails_with_what_the_hook_said() {
    use std::os::unix::fs::PermissionsExt as _;

    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("first");
    repo.run(&["checkout", "-q", "-b", "side"]);
    repo.write("b.rs", "b\n");
    repo.commit_all("on side");
    repo.run(&["checkout", "-q", "main"]);
    repo.write("c.rs", "c\n");
    repo.commit_all("on main");
    let hook = repo.path().join(".git/hooks/pre-merge-commit");
    fs::write(&hook, "#!/bin/sh\necho refused by the hook >&2\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let error = GitCli::from_env()
        .merge(&repo.path(), Trust::Trusted, "side")
        .unwrap_err();
    assert!(
        error.to_string().contains("refused by the hook"),
        "{error:#}"
    );
}

/// `git credential fill` asks for a username as a fetch from a remote that wants one does.
#[cfg(unix)]
#[test]
fn a_runner_that_never_prompts_runs_no_askpass_program() {
    use std::{io::Write as _, os::unix::fs::PermissionsExt as _, process::Stdio};

    let repo = Repo::new();
    let asked = repo.dir.path().join("asked");
    let askpass = repo.dir.path().join("askpass");
    let script = format!("#!/bin/sh\ntouch '{}'\necho someone\n", asked.display());
    fs::write(&askpass, script).unwrap();
    fs::set_permissions(&askpass, fs::Permissions::from_mode(0o755)).unwrap();
    let (cli, path) = (GitCli::from_env(), repo.path());
    let fill = |prompts: Prompts| {
        let runner = cli.writing(&path, Trust::Trusted).unwrap();
        let mut command = runner.prompting(prompts).command().unwrap();
        if prompts == Prompts::Allowed {
            // As when the environment names none, which outranks core.askPass.
            command.env_remove("GIT_ASKPASS");
        }
        let core_askpass = format!("core.askPass={}", askpass.display());
        command
            .args(["-c", &core_askpass, "credential", "fill"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command.spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        input
            .write_all(b"protocol=https\nhost=example.com\n\n")
            .unwrap();
        drop(input);
        child.wait().unwrap();
        fs::remove_file(&asked).is_ok()
    };
    assert!(!fill(Prompts::Never), "asked for a password");
    assert!(fill(Prompts::Allowed), "the askpass program never ran");
}

/// SSH that never answers stands in for an unreachable host or a prompt on a terminal.
#[cfg(unix)]
#[test]
fn a_fetch_nobody_can_answer_is_stopped_at_its_time_limit() {
    use std::{os::unix::fs::PermissionsExt as _, time::Duration};

    let repo = Repo::new();
    repo.commit_all_empty("first");
    let ssh = repo.dir.path().join("ssh");
    fs::write(&ssh, "#!/bin/sh\nexec sleep 60\n").unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
    repo.run(&["config", "core.sshCommand", &ssh.display().to_string()]);
    repo.run(&["remote", "add", "origin", "ssh://example.invalid/repo.git"]);

    let (cli, path) = (GitCli::from_env(), repo.path());
    let runner = cli.writing(&path, Trust::Trusted).unwrap();
    let runner = runner
        .prompting(Prompts::Never)
        .limited(Duration::from_secs(1));
    let error = remote::fetch(&runner).unwrap_err();
    assert!(error.to_string().contains("was stopped"), "{error:#}");
}

/// `git branch -d` compares with HEAD, which here lacks the merge.
#[test]
fn a_branch_the_base_merged_is_deleted_wherever_head_is() {
    let repo = Repo::new();
    repo.commit(1_000_000_000);
    repo.run(&["branch", "side"]);
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit(1_000_000_100);
    repo.run(&["checkout", "-q", "main"]);
    repo.run(&["merge", "-q", "--no-ff", "--no-edit", "feat"]);
    repo.run(&["checkout", "-q", "side"]);
    let (cli, path) = (GitCli::from_env(), repo.path());
    let unmerged = || cli.unmerged(&path, Trust::Trusted, None).unwrap();
    assert_eq!(unmerged().base.as_deref(), Some("main"));
    assert!(unmerged().commits.is_empty(), "{:?}", unmerged().commits);
    cli.delete_branch(&path, Trust::Trusted, "feat", None, Loss::Refuse)
        .unwrap();
    assert!(repo.read().branches.iter().all(|it| it.name != "feat"));

    repo.commit(1_000_000_200);
    let lacked: Vec<_> = unmerged().commits.into_iter().collect();
    assert_eq!(lacked, [("side".into(), 1)]);
}

#[test]
fn a_locked_worktree_whose_folder_is_gone_is_left_out() {
    let repo = Repo::new();
    repo.commit(1_000_000_000);
    repo.run(&["worktree", "add", "-q", "-b", "locked", "../locked"]);
    repo.run(&["worktree", "lock", "../locked"]);
    fs::remove_dir_all(repo.dir.path().join("locked")).unwrap();
    assert_eq!(repo.read().worktrees.len(), 1);
}

/// macOS and Windows don't allow folder names that aren't UTF-8.
#[cfg(target_os = "linux")]
#[test]
fn reads_a_worktree_path_that_isnt_utf8() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

    let repo = Repo::new();
    repo.commit(1_000_000_000);
    let name = OsStr::from_bytes(b"linked-\xff");
    check(
        repo.command()
            .args(["worktree", "add", "-q", "-b", "odd"])
            .arg(repo.dir.path().join(name)),
    );
    let worktrees = repo.read().worktrees;
    assert_eq!(worktrees[1].path.file_name(), Some(name));
}

#[test]
fn a_detached_head_is_its_commit_even_partway_through_a_rebase() {
    let (cli, repo) = (GitCli::from_env(), diverged(true));
    repo.run(&["checkout", "-q", "--detach"]);
    let head = || repo.read().worktrees[0].head.clone();
    assert_eq!(head(), Head::Detached(repo.rev_parse("HEAD").into()));

    let rebase = repo
        .command()
        .args(["rebase", "-q", "origin/main"])
        .output();
    assert!(!rebase.unwrap().status.success(), "nothing conflicted");
    let changes = cli.changes(&repo.path(), Trust::Trusted, Earlier::up_to(0), None);
    assert!(changes.unwrap().rebasing().is_some());
    assert_eq!(head(), Head::Detached(repo.rev_parse("HEAD").into()));
}

#[test]
fn an_uncommitted_change_is_the_last_change() {
    let repo = Repo::new();
    repo.commit(1_000_000_000);
    assert_eq!(repo.read().worktrees[0].last_change, at(1_000_000_000));
    fs::write(repo.path().join("file"), "edited").unwrap();
    assert!(repo.read().worktrees[0].last_change > at(1_000_000_000));
}

#[test]
fn uncommitted_files_have_their_status_and_line_counts() {
    let repo = Repo::new();
    repo.write("kept.rs", "a\nb\nc\n");
    repo.commit_all("first");
    repo.write("kept.rs", "a\nB\nc\nd\n");
    repo.run(&["add", "kept.rs"]);
    repo.write("kept.rs", "a\nB\nc\nd\ne\n");
    repo.write("new folder/notes.md", "one\ntwo\n");
    let changes = repo.changes();
    let kept = changes.file(Path::new("kept.rs")).unwrap();
    assert_eq!(kept.staging(), Staging::Partly);
    assert_eq!((kept.added, kept.removed), (3, 1));
    let notes = changes.file(Path::new("new folder/notes.md")).unwrap();
    assert_eq!(notes.worktree, Some(FileStatus::Untracked));
    assert_eq!((notes.added, notes.removed), (2, 0));
}

#[test]
fn a_branch_lists_its_own_commits_newest_first() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("on main");
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.write("a.rs", "a\nb\n");
    repo.commit_all("first on feat");
    repo.run(&["mv", "a.rs", "b.rs"]);
    repo.commit_all("rename");
    let changes = repo.changes();
    assert_eq!(changes.base.unwrap().branch, "main");
    let titles: Vec<_> = changes
        .commits
        .iter()
        .map(|commit| commit.title.to_string())
        .collect();
    assert_eq!(titles, ["rename", "first on feat"]);
    let files = |nth: usize| repo.files_in(&changes.commits[nth].sha);
    let renamed = &files(0)[0];
    assert_eq!(renamed.index, Some(FileStatus::Renamed));
    assert_eq!(renamed.renamed_from.as_deref(), Some(Path::new("a.rs")));
    let first = &files(1)[0];
    assert_eq!((first.added, first.removed), (1, 0));

    let key = FileKey {
        source: Source::Commit(changes.commits[1].sha.clone()),
        path: "a.rs".into(),
    };
    let versions = repo.versions(&key, None);
    assert_eq!(versions.old, Version::Text("a\n".into()));
    assert_eq!(versions.new, Version::Text("a\nb\n".into()));
}

#[test]
fn commits_the_upstream_has_are_pushed() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("on main");
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit_all_empty("pushed");
    repo.run(&[
        "config",
        "remote.origin.url",
        "https://example.com/repo.git",
    ]);
    repo.run(&[
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    repo.run(&["config", "branch.feat.remote", "origin"]);
    repo.run(&["config", "branch.feat.merge", "refs/heads/feat"]);
    repo.run(&["update-ref", "refs/remotes/origin/feat", "HEAD"]);
    repo.commit_all_empty("not pushed");
    let changes = repo.changes();
    let pushed: Vec<_> = changes.commits.iter().map(|commit| commit.pushed).collect();
    assert_eq!(pushed, [false, true]);
    let upstream = changes.upstream.unwrap();
    assert_eq!((upstream.remote.as_ref(), upstream.behind), ("origin", 0));
}

#[test]
fn a_local_base_behind_its_remote_lends_no_commits() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("on main");
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit_all_empty("fetched to origin/main");
    repo.run(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.run(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    repo.commit_all_empty("on feat");
    let titles: Vec<_> = repo
        .changes()
        .commits
        .iter()
        .map(|commit| commit.title.to_string())
        .collect();
    assert_eq!(titles, ["on feat"]);
}

#[test]
fn a_file_removed_from_the_index_is_listed_once_as_untracked() {
    let repo = Repo::new();
    repo.write("a.rs", "a\nb\n");
    repo.commit_all("on main");
    repo.run(&["rm", "-q", "--cached", "a.rs"]);
    let changes = repo.changes();
    assert_eq!(changes.uncommitted.len(), 1);
    assert_eq!(changes.uncommitted[0].worktree, Some(FileStatus::Untracked));
}

#[test]
fn earlier_commits_start_where_the_branch_left_its_base() {
    let repo = Repo::new();
    for title in ["first", "second", "third"] {
        repo.commit_all_empty(title);
    }
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit_all_empty("on feat");
    repo.run(&["checkout", "-q", "main"]);
    repo.commit_all_empty("on main since");
    repo.run(&["checkout", "-q", "feat"]);
    let earlier = |count| -> Vec<String> {
        let changes = GitCli::from_env()
            .changes(&repo.path(), Trust::Trusted, Earlier::up_to(count), None)
            .unwrap();
        let titles = changes
            .earlier
            .iter()
            .map(|commit| commit.title.to_string());
        titles.collect()
    };
    assert_eq!(earlier(2), ["third", "second"]);
    assert_eq!(earlier(usize::MAX), ["third", "second", "first"]);
}

#[test]
fn earlier_commits_include_what_each_merge_brought_in() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("first");
    repo.run(&["checkout", "-q", "-b", "side"]);
    repo.write("a.rs", "a\nb\n");
    repo.commit_all("side one");
    repo.write("b.rs", "b\n");
    repo.commit_all("side two");
    repo.run(&["checkout", "-q", "main"]);
    repo.run(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit_all_empty("on feat");
    let changes = GitCli::from_env()
        .changes(
            &repo.path(),
            Trust::Trusted,
            Earlier::up_to(usize::MAX),
            None,
        )
        .unwrap();
    let titles: Vec<_> = changes
        .earlier
        .iter()
        .map(|commit| commit.title.to_string())
        .collect();
    assert_eq!(titles, ["merge side", "side two", "side one", "first"]);
    let merged = repo.files_in(&changes.earlier[0].sha);
    let merged: Vec<_> = merged.iter().map(|file| file.path.clone()).collect();
    assert_eq!(merged, [PathBuf::from("a.rs"), PathBuf::from("b.rs")]);
}

#[test]
fn earlier_commits_leave_out_merges_when_asked_but_the_branch_keeps_its_own() {
    let repo = Repo::new();
    repo.commit_all_empty("first");
    repo.run(&["checkout", "-q", "-b", "side"]);
    repo.commit_all_empty("side one");
    repo.commit_all_empty("side two");
    repo.run(&["checkout", "-q", "main"]);
    repo.run(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit_all_empty("on feat");
    repo.run(&["checkout", "-q", "-b", "topic"]);
    repo.commit_all_empty("on topic");
    repo.run(&["checkout", "-q", "feat"]);
    repo.run(&["merge", "-q", "--no-ff", "-m", "merge topic", "topic"]);
    let titles = |commits: &[Commit]| -> Vec<String> {
        commits.iter().map(|it| it.title.to_string()).collect()
    };
    let without = |count| {
        let earlier = Earlier {
            count,
            merges: false,
        };
        GitCli::from_env()
            .changes(&repo.path(), Trust::Trusted, earlier, None)
            .unwrap()
    };
    let changes = without(usize::MAX);
    assert_eq!(titles(&changes.earlier), ["side two", "side one", "first"]);
    assert_eq!(
        titles(&changes.commits),
        ["merge topic", "on topic", "on feat"]
    );
    assert!(changes.commits[0].merge);
    assert_eq!(titles(&without(1).earlier), ["side two"]);
}

/// The titles of up to `wanted` of the commits from before `feat`, which is made off main.
fn earlier_titles(repo: &Repo, wanted: Earlier) -> Vec<String> {
    let changes = GitCli::from_env().changes(&repo.path(), Trust::Trusted, wanted, None);
    let earlier = changes.unwrap().earlier;
    earlier.iter().map(|it| it.title.to_string()).collect()
}

/// The clock went back after `on main`, so Git lists it before `on topic`, which is built on it
/// through `merge side`.
#[test]
fn no_commit_is_listed_above_one_built_on_it_even_through_a_hidden_merge() {
    let repo = Repo::new();
    let commit = |seconds, title| {
        repo.run_at(seconds, &["commit", "-q", "--allow-empty", "-m", title]);
    };
    let merge = |seconds, title, branch| {
        repo.run_at(seconds, &["merge", "-q", "--no-ff", "-m", title, branch]);
    };
    commit(1_000_000_100, "first");
    repo.run(&["checkout", "-q", "-b", "side"]);
    commit(1_000_000_200, "side");
    repo.run(&["checkout", "-q", "main"]);
    commit(1_000_000_900, "on main");
    repo.run(&["checkout", "-q", "-b", "topic"]);
    merge(1_000_000_300, "merge side", "side");
    commit(1_000_000_400, "on topic");
    repo.run(&["checkout", "-q", "main"]);
    merge(1_000_000_500, "merge topic", "topic");
    repo.run(&["checkout", "-q", "-b", "feat"]);
    let all = [
        "merge topic",
        "on topic",
        "merge side",
        "on main",
        "side",
        "first",
    ];
    assert_eq!(earlier_titles(&repo, Earlier::up_to(usize::MAX)), all);
    let without = |count| {
        let merges = false;
        earlier_titles(&repo, Earlier { count, merges })
    };
    assert_eq!(
        without(usize::MAX),
        ["on topic", "on main", "side", "first"]
    );
    assert_eq!(without(1), ["on topic"]);
}

#[test]
fn commits_below_many_hidden_merges_are_listed() {
    let repo = Repo::new();
    repo.commit_all_empty("first");
    repo.commit_all_empty("second");
    repo.add_commits(120, "merge refs/heads/main~1\n");
    repo.run(&["checkout", "-q", "-b", "feat"]);
    let wanted = Earlier {
        count: 2,
        merges: false,
    };
    assert_eq!(earlier_titles(&repo, wanted), ["second", "first"]);
}

#[test]
fn the_history_goes_on_where_the_branchs_own_commits_are_cut_off() {
    let repo = Repo::new();
    repo.commit_all_empty("first");
    repo.run(&["branch", "old"]);
    repo.add_commits(99, "");
    let read = |repo: &Repo| {
        let changes = repo.changes();
        (changes.commits.len(), changes.cut_off)
    };
    assert_eq!(read(&repo), (100, false));
    repo.add_commits(60, "");
    assert_eq!(read(&repo), (100, true));
    let history = GitCli::from_env().history(&repo.path(), Trust::Trusted);
    let history = History::new(history.unwrap());
    let unlisted: Vec<_> = history.unlisted(&repo.changes()).collect();
    assert_eq!(unlisted.len(), 60);
    assert_eq!(unlisted[59].title, "first");
    let from_old = GitCli::from_env()
        .changes(&repo.path(), Trust::Trusted, Earlier::up_to(5), Some("old"))
        .unwrap();
    assert!(from_old.cut_off);
    assert!(
        from_old.earlier.is_empty(),
        "the base's come before the rest"
    );
}

#[test]
fn a_named_base_takes_the_place_of_the_guess() {
    let repo = Repo::new();
    repo.commit_all_empty("on main");
    repo.run(&["checkout", "-q", "-b", "dev"]);
    repo.commit_all_empty("on dev");
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit_all_empty("on feat");
    let read = |base| {
        let changes = GitCli::from_env()
            .changes(&repo.path(), Trust::Trusted, Earlier::up_to(0), base)
            .unwrap();
        let titles: Vec<_> = changes
            .commits
            .iter()
            .map(|it| it.title.to_string())
            .collect();
        (changes.base.unwrap().branch.to_string(), titles)
    };
    assert_eq!(
        read(None),
        ("main".into(), vec!["on feat".into(), "on dev".into()])
    );
    assert_eq!(read(Some("dev")), ("dev".into(), vec!["on feat".into()]));
    assert!(repo.changes_from("dev").base.unwrap().named);
    assert!(!repo.changes().base.unwrap().named);
}

#[test]
fn a_named_base_only_the_remote_has_counts() {
    let repo = Repo::new();
    repo.commit_all_empty("on main");
    repo.commit_all_empty("on origin/dev");
    repo.run(&["update-ref", "refs/remotes/origin/dev", "HEAD"]);
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit_all_empty("on feat");
    let changes = repo.changes_from("dev");
    assert_eq!(changes.unknown_base, None);
    assert_eq!(changes.base.unwrap().branch, "dev");
    assert_eq!(changes.commits.len(), 1);
}

#[test]
fn a_forks_named_base_can_be_on_origin() {
    let repo = Repo::new();
    repo.commit_all_empty("on main");
    repo.commit_all_empty("on origin/dev");
    repo.run(&["update-ref", "refs/remotes/origin/dev", "HEAD"]);
    repo.run(&["checkout", "-q", "-b", "feat"]);
    repo.commit_all_empty("on feat");
    repo.run(&["config", "remote.fork.url", "https://example.com/fork.git"]);
    repo.run(&[
        "config",
        "remote.fork.fetch",
        "+refs/heads/*:refs/remotes/fork/*",
    ]);
    repo.run(&["config", "branch.feat.remote", "fork"]);
    repo.run(&["config", "branch.feat.merge", "refs/heads/feat"]);
    repo.run(&["update-ref", "refs/remotes/fork/feat", "HEAD"]);
    let changes = repo.changes_from("dev");
    assert_eq!(changes.upstream.unwrap().remote, "fork");
    assert_eq!(changes.unknown_base, None);
    assert_eq!(changes.commits.len(), 1);
}

#[test]
fn a_named_base_that_resolves_to_a_file_is_unknown() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("on main");
    repo.run(&["checkout", "-q", "-b", "feat"]);
    let changes = repo.changes_from("main:a.rs");
    assert_eq!(changes.unknown_base.as_deref(), Some("main:a.rs"));
    assert_eq!(changes.base.unwrap().branch, "main");
}

#[test]
fn the_named_base_itself_has_no_base() {
    let repo = Repo::new();
    repo.commit_all_empty("on main");
    repo.run(&["checkout", "-q", "-b", "dev"]);
    let changes = repo.changes_from("dev");
    assert!(changes.base.is_none());
    assert_eq!(changes.unknown_base, None);
}

#[test]
fn the_base_branch_itself_has_no_base() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("on main");
    let changes = repo.changes();
    assert!(changes.base.is_none());
    assert_eq!(changes.commits.len(), 1);
}

#[test]
fn versions_name_the_commit_they_were_read_from() {
    let repo = Repo::new();
    repo.write("old.js", "const x = 1;\n");
    repo.commit_all("initial");
    let head = repo.rev_parse("HEAD");
    repo.run(&["mv", "old.js", "new.ts"]);
    let versions = repo.versions(&uncommitted("new.ts"), Some(Path::new("old.js")));
    assert_eq!(versions.old_source.path, Path::new("old.js"));
    assert_eq!(versions.new_source.path, Path::new("new.ts"));
    assert_eq!(
        versions.old_source.origin,
        FileOrigin::Commit(Some(head.clone()))
    );
    assert_eq!(versions.new_source.origin, FileOrigin::Worktree);
    assert_eq!(versions.old, versions.new);
    repo.commit_all("rename");
    let sha = repo.rev_parse("HEAD");
    let committed = repo.versions(
        &FileKey {
            source: Source::Commit(sha.clone().into()),
            path: "new.ts".into(),
        },
        Some(Path::new("old.js")),
    );
    assert_eq!(committed.old_source, versions.old_source);
    assert_eq!(committed.new_source.path, Path::new("new.ts"));
    assert_eq!(committed.new_source.origin, FileOrigin::Commit(Some(sha)));
    assert_eq!(committed.old, versions.old);
    assert_eq!(committed.new, versions.new);
    repo.commit_all_empty("advance HEAD without changing text");
    let refreshed = repo.versions(&uncommitted("new.ts"), None);
    assert_eq!(refreshed.old, committed.new);
    assert_ne!(refreshed.old_source.origin, committed.new_source.origin);
}

#[test]
fn a_file_has_no_old_version_before_the_first_commit_or_in_a_root_commit() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    let before = repo.versions(&uncommitted("a.rs"), None);
    assert!(matches!(before.old, Version::Missing));
    assert_eq!(before.old_source.path, Path::new("a.rs"));
    assert_eq!(before.old_source.origin, FileOrigin::Commit(None));
    assert_eq!(before.new_source.origin, FileOrigin::Worktree);
    repo.commit_all("first");
    let sha = repo.changes().commits[0].sha.to_string();
    let key = FileKey {
        source: Source::Commit(sha.into()),
        path: "a.rs".into(),
    };
    let root = repo.versions(&key, None);
    assert!(matches!(root.old, Version::Missing));
    assert!(matches!(root.new, Version::Text(_)));
    assert_eq!(root.old_source.origin, FileOrigin::Commit(None));
    assert!(matches!(
        root.new_source.origin,
        FileOrigin::Commit(Some(_))
    ));
}

#[test]
fn a_revision_git_cant_list_fails_instead_of_reading_as_missing() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    repo.commit_all("first");
    // A blob's id names an object that exists, but ls-tree can't list it.
    let key = FileKey {
        source: Source::Commit(repo.rev_parse("HEAD:a.rs").into()),
        path: "a.rs".into(),
    };
    assert!(repo.try_versions(Trust::Trusted, &key, None).is_err());
}

#[test]
fn files_read_together_each_keep_their_own_text() {
    let repo = Repo::new();
    repo.write(".gitattributes", "*.crlf text eol=crlf\n");
    const LIKE_AN_ANSWER: &str = "0123abcd blob 3\nabc\n0123abcd missing\n";
    let mut files = vec![
        (
            "converted.crlf",
            "one\ntwo\nthree\n",
            "one\r\ntwo\r\nthree\r\n",
        ),
        ("empty", "", ""),
        ("no newline at the end", "one\ntwo", "one\ntwo"),
        ("only newlines", "\n\n", "\n\n"),
        ("like an answer", LIKE_AN_ANSWER, LIKE_AN_ANSWER),
        ("café", "named\n", "named\n"),
        ("last", "last\n", "last\n"),
    ];
    if cfg!(unix) {
        files.insert(3, ("a newline\nin the name", "named\n", "named\n"));
    }
    for (path, text, _) in &files {
        repo.write(path, text);
    }
    fs::write(repo.path().join("binary"), b"\0\n\xff").unwrap();
    repo.commit_all("first");
    repo.write("new", "not committed\n");

    let paths: Vec<_> = files.iter().map(|(path, ..)| *path).collect();
    let paths = [&["binary", "new"], &paths[..], &["nowhere"]].concat();
    let read = repo.versions_of(&paths).into_iter();
    let old: Vec<_> = read.map(|versions| versions.unwrap().old).collect();
    let texts = files.iter().map(|(.., text)| Version::Text((*text).into()));
    let expected: Vec<_> = [
        Version::Binary(b"\0\n\xff".as_slice().into()),
        Version::Missing,
    ]
    .into_iter()
    .chain(texts)
    .chain([Version::Missing])
    .collect();
    assert_eq!(old, expected);
}

#[test]
fn a_damaged_file_fails_alone() {
    let repo = Repo::new();
    let text = |path: &str| format!("{path}\n").repeat(1000);
    let paths = ["a", "b", "cut short", "c", "gone", "d"];
    for path in paths {
        repo.write(path, text(path));
    }
    repo.commit_all("first");
    // Git stops at an object that's cut short, and goes on past one that's gone.
    let cut_short = repo.writable_object("HEAD:cut short");
    let object = fs::read(&cut_short).unwrap();
    fs::write(cut_short, &object[..object.len() / 2]).unwrap();
    fs::remove_file(repo.writable_object("HEAD:gone")).unwrap();
    for (path, read) in paths.iter().zip(repo.versions_of(&paths)) {
        match *path {
            "cut short" | "gone" => assert!(read.is_err(), "{path} was read"),
            _ => assert_eq!(read.unwrap().old, Version::Text(text(path))),
        }
    }
}

/// The Files panel joins paths from their parts, so on Windows they're written with `\`. Git finds
/// a `.gitattributes` in a subfolder only for a path written with `/`.
#[test]
fn a_path_joined_from_its_parts_is_converted_as_its_folder_says() {
    let repo = Repo::new();
    repo.write("sub/.gitattributes", "deep/* text eol=crlf\n");
    repo.write("sub/deep/file", "one\n");
    repo.commit_all("first");
    let joined: PathBuf = ["sub", "deep", "file"].iter().collect();
    let read = repo.versions_of(&[joined.to_str().unwrap()]).remove(0);
    assert_eq!(read.unwrap().old, Version::Text("one\r\n".into()));

    repo.run(&["checkout", "-q", "-b", "side"]);
    repo.write("sub/deep/file", "side\n");
    repo.commit_all("on side");
    repo.run(&["checkout", "-q", "main"]);
    repo.write("sub/deep/file", "main\n");
    repo.commit_all("on main");
    let (cli, path) = (GitCli::from_env(), repo.path());
    let merged = cli.merge(&path, Trust::Trusted, "side").unwrap();
    assert_eq!(merged, Merged::Conflicted);
    let sides = cli.conflict_sides(&path, Trust::Trusted, &joined).unwrap();
    assert_eq!(sides.theirs, Version::Text("side\r\n".into()));
}

#[test]
fn more_files_than_one_command_can_name_are_all_read() {
    let repo = Repo::new();
    let folder = "a/folder/with/a/name/long/enough/that/a/few/hundred/files/fill/a/command";
    let paths: Vec<_> = (0..500).map(|file| format!("{folder}/{file}")).collect();
    for path in &paths {
        repo.write(path, path);
    }
    repo.commit_all("first");
    let paths: Vec<_> = paths.iter().map(String::as_str).collect();
    for (path, read) in paths.iter().zip(repo.versions_of(&paths)) {
        assert_eq!(read.unwrap().old, Version::Text((*path).into()));
    }
}

/// Git answers each line as it reads it, so both pipes fill unless the answers are read while
/// the lines are written. That takes a few times the 64 KB a pipe holds. Many more lines would take
/// Git on Windows, which is slow to look up each name, over the time limit.
#[test]
fn git_answers_more_than_a_pipe_holds_while_it_still_has_input_to_read() {
    let repo = Repo::new();
    let input = "no-such-object\n".repeat(20_000);
    let (path, asked) = (repo.path(), input.clone());
    let (done, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let cli = GitCli::from_env();
        let git = cli.at(&path, Trust::Trusted).unwrap();
        let args = ["cat-file", "--batch-check"];
        done.send(git.git_with_input(&args, Some(asked.as_bytes())))
    });
    let answered = answered.recv_timeout(Duration::from_secs(60));
    let answered = answered.expect("Git never finished").unwrap();
    let answers = String::from_utf8(answered).unwrap();
    assert_eq!(answers.lines().count(), input.lines().count());
}

#[test]
fn staging_takes_paths_with_glob_characters_literally() {
    let repo = Repo::new();
    repo.write("kept.rs", "a\n");
    repo.write("gone.rs", "one\ntwo\nthree\n");
    repo.commit_all("first");
    repo.write("kept.rs", "a\nb\n");
    fs::remove_file(repo.path().join("gone.rs")).unwrap();
    repo.write("new [a].rs", "other\n");
    let paths: Vec<PathBuf> = ["kept.rs", "gone.rs", "new [a].rs"]
        .map(PathBuf::from)
        .into();
    let staging = |repo: &Repo| -> Vec<Staging> {
        let changes = repo.changes();
        paths
            .iter()
            .map(|path| changes.file(path).unwrap().staging())
            .collect()
    };

    repo.set_staged(&paths, true).unwrap();
    assert_eq!(staging(&repo), [Staging::Staged; 3]);

    repo.set_staged(&paths[..1], false).unwrap();
    assert_eq!(
        staging(&repo),
        [Staging::Unstaged, Staging::Staged, Staging::Staged]
    );

    repo.set_staged(&paths, false).unwrap();
    assert_eq!(staging(&repo), [Staging::Unstaged; 3]);
    let new = repo.changes();
    let new = new.file(Path::new("new [a].rs")).unwrap();
    assert_eq!(new.worktree, Some(FileStatus::Untracked));
}

#[test]
fn staging_works_before_the_first_commit() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    let paths = [PathBuf::from("a.rs")];
    repo.set_staged(&paths, true).unwrap();
    assert_eq!(repo.changes().uncommitted[0].staging(), Staging::Staged);
    repo.set_staged(&paths, false).unwrap();
    assert_eq!(repo.changes().uncommitted[0].staging(), Staging::Unstaged);
}

#[test]
fn staging_a_path_git_doesnt_know_fails_with_gits_reason() {
    let repo = Repo::new();
    repo.write("a.rs", "a\n");
    let error = repo
        .set_staged(&[PathBuf::from("missing.rs")], true)
        .unwrap_err();
    assert!(error.to_string().contains("missing.rs"), "{error}");
}

#[test]
fn keeps_the_table_of_states() {
    contract::states(&|state, check| {
        check(&GitCli::from_env(), &in_state(state).path());
    });
}

#[test]
fn keeps_the_contract_for_conflicts_a_stash_left() {
    for keeps in [
        contract::a_stashs_conflicts_are_settled_and_ended,
        contract::committing_ends_a_stashs_conflicts,
    ] {
        let repo = in_state(State::StashPopConflicts);
        keeps(&GitCli::from_env(), &repo.path());
    }
}

#[test]
fn keeps_the_contract_for_a_revert() {
    for keeps in [
        contract::a_revert_is_staged_and_taken_back,
        contract::a_revert_that_conflicts_is_taken_back,
        contract::a_revert_that_conflicts_is_ended,
    ] {
        keeps(&GitCli::from_env(), &in_state(State::Clean).path());
    }
}

#[test]
fn keeps_the_contract_for_a_cherry_pick() {
    for keeps in [
        contract::a_cherry_pick_is_committed,
        contract::a_cherry_pick_settled_to_nothing_ends,
    ] {
        keeps(&GitCli::from_env(), &in_state(State::PickStopped).path());
    }
    let repo = in_state(State::Clean);
    contract::a_run_of_cherry_picks_goes_on(&GitCli::from_env(), &repo.path(), |commits| {
        stop_picking(&repo, &[&off_main(&repo, commits)]);
    });
}

/// Makes commits on top of the one before `main`'s, and returns their range.
fn off_main(repo: &Repo, commits: Vec<BranchCommit>) -> String {
    repo.run(&["switch", "-q", "--detach", "main~1"]);
    for BranchCommit { message, files } in commits {
        for (path, text) in files {
            repo.write(path, &text);
        }
        repo.run(&["add", "-A"]);
        repo.run(&["commit", "-q", "--allow-empty", "-m", message]);
    }
    let picked = format!("main~1..{}", repo.rev_parse("HEAD"));
    repo.run(&["switch", "-q", "main"]);
    picked
}

fn commit_of(message: &'static str, path: &'static str, text: &str) -> BranchCommit {
    BranchCommit {
        message,
        files: vec![(path, text.to_owned())],
    }
}

fn stop_picking(repo: &Repo, args: &[&str]) {
    let picked = repo.command().arg("cherry-pick").args(args).output();
    assert!(!picked.unwrap().status.success(), "it didn't stop");
}

#[test]
fn keeps_the_contract_for_a_stash_that_conflicts() {
    for keeps in [
        contract::a_popped_stash_is_dropped_with_its_conflicts,
        contract::a_pop_says_when_a_new_file_was_left_out,
    ] {
        keeps(&GitCli::from_env(), &in_state(State::Clean).path());
    }
}

/// Every worktree shares the list, so one can add to it while another settles conflicts.
#[test]
fn a_popped_stash_is_dropped_wherever_its_listed() {
    let repo = in_state(State::StashPopConflicts);
    let git = GitCli::from_env();
    let sha = repo.changes().stashes[0].sha.clone();
    let Some(InProgress::Settling(settling)) = repo.changes().in_progress else {
        panic!("it didn't conflict");
    };
    let merged = settling.merged.unwrap();
    repo.write("f.txt", "both\n");
    repo.run(&["add", "f.txt"]);
    let elsewhere = repo.dir.path().join("elsewhere");
    let elsewhere = elsewhere.to_str().unwrap();
    repo.run(&["worktree", "add", "-q", "-b", "elsewhere", elsewhere]);
    fs::write(Path::new(elsewhere).join("other.txt"), "newer\n").unwrap();
    git.stash(Path::new(elsewhere), Trust::Trusted, "Newer")
        .unwrap();
    let before = repo.changes().stashes;
    assert_eq!(before[1].sha, sha);

    let popped = Popped { sha, merged };
    git.end_settling(&repo.path(), Trust::Trusted, Some(&popped))
        .unwrap();
    let after = repo.changes().stashes;
    assert_eq!(after, [&before[..1], &before[2..]].concat());
}

fn in_state(state: State) -> Repo {
    let repo = Repo::new();
    for step in state.recipe() {
        match step {
            Step::Write(path, text) => repo.write(path, text),
            Step::Git(args) => repo.run(args),
            Step::Stops(args) => {
                let stopped = repo.command().args(args).output().unwrap();
                assert!(!stopped.status.success(), "{args:?} went ahead");
            }
        }
    }
    repo
}

model::git_contract!(keeps_the_git_contract, |check| {
    let repo = contract_sample();
    check(&GitCli::from_env(), &repo.path());
});

fn contract_sample() -> Repo {
    let repo = Repo::new();
    repo.write("modified.rs", "a\nb\n");
    repo.write("deleted.rs", "gone\n");
    repo.write("renamed_in_commit.rs", "one\ntwo\nthree\n");
    repo.write("deleted_in_commit.rs", "gone\n");
    repo.write("renamed.rs", "four\nfive\nsix\n");
    repo.commit_all("first");
    repo.run(&["mv", "renamed_in_commit.rs", "moved_in_commit.rs"]);
    repo.commit_all("rename");
    repo.run(&["rm", "-q", "deleted_in_commit.rs"]);
    repo.commit_all("delete");
    // The newest commit has a file changed again since, and one that isn't.
    repo.write("modified.rs", "a\nb\nc\n");
    repo.write("moved_in_commit.rs", "one\ntwo\nthree\nfour\n");
    repo.commit_all("edit");
    repo.run(&["worktree", "add", "-q", "-b", "feat", "../linked"]);
    // Named to be listed after `linked`, which the contract takes as the second worktree.
    repo.run(&["worktree", "add", "-q", "--detach", "../probe"]);
    repo.run(&["branch", "spare"]);
    repo.run(&["init", "-q", "--bare", "../remote.git"]);
    repo.run(&["remote", "add", "origin", "../remote.git"]);
    repo.run(&["push", "-q", "origin", "feat"]);
    repo.write("modified.rs", "a\nB\nc\n");
    fs::remove_file(repo.path().join("deleted.rs")).unwrap();
    repo.write("new.rs", "new\n");
    repo.run(&["mv", "renamed.rs", "moved.rs"]);
    repo.write("moved.rs", "four\nfive\nsix\nseven\n");
    repo
}

/// A merge that Git committed itself, as a merge made in Tarkka is, on a branch with a commit
/// of its own. Amending it must keep both of its parents.
#[test]
fn keeps_the_contract_for_a_merge_commit() {
    let repo = Repo::new();
    repo.write("file", "base\n");
    repo.commit_all("base");
    repo.run(&["switch", "-q", "-c", "other"]);
    repo.write("other", "theirs\n");
    repo.commit_all("theirs");
    repo.run(&["switch", "-q", "-c", "feat", "main"]);
    repo.write("mine", "mine\n");
    repo.commit_all("mine");
    repo.run(&["merge", "-q", "--no-ff", "--no-edit", "other"]);
    let parents = |repo: &Repo| {
        let mut listed = repo.command();
        listed.args(["rev-list", "--parents", "-n1", "HEAD"]);
        let listed = String::from_utf8(listed.output().unwrap().stdout).unwrap();
        listed.split_whitespace().count() - 1
    };
    assert_eq!(parents(&repo), 2);
    let git = GitCli::from_env();
    let base = git.changes(
        &repo.path(),
        Trust::Trusted,
        Earlier::up_to(0),
        Some("main"),
    );
    assert!(base.unwrap().commits[0].merge);

    contract::merge_commit(&git, &repo.path());
    assert_eq!(parents(&repo), 2, "amending dropped a parent");
    assert!(
        repo.merged("other"),
        "the other branch no longer counts as merged"
    );
}

/// The merge the sample's is a copy of, so the sample's texts are what Git writes.
#[test]
fn keeps_the_contract_for_a_merge_that_stops() {
    use model::fixtures::{Incoming, WORK_SETUP, icon, work_setup};
    let files = [work_setup(), vec![icon()]].concat();
    let repo = Repo::new();
    repo.run(&["config", "merge.conflictStyle", "merge"]);
    let commit = |side: fn(&Incoming) -> &Version, message: &str| {
        for file in &files {
            let path = file.path.to_str().unwrap();
            match side(file).bytes() {
                Some(contents) => repo.write(path, contents),
                None => drop(fs::remove_file(repo.path().join(path))),
            }
        }
        repo.commit_all(message);
    };
    repo.write("own", "base\n");
    commit(|file| &file.base, "base");
    repo.run(&["switch", "-q", "-c", WORK_SETUP]);
    commit(|file| &file.theirs, "theirs");
    repo.run(&["switch", "-q", "main"]);
    commit(|file| &file.ours, "ours");
    repo.write("own", "edited\n");
    let git = GitCli::from_env();
    contract::a_merge_that_stops(&git, &repo.path(), WORK_SETUP, &files);
}

/// A repository whose remote has pull request 1, which the repository lacks. The base branch has
/// gone on since the pull request's started.
fn with_pull_request() -> (Repo, PullRequestCommits) {
    let repo = Repo::new();
    repo.write("edited", "a\n");
    repo.write("moved from", "one\ntwo\nthree\n");
    repo.write("removed", "gone\n");
    repo.commit_all("first");
    repo.run(&["clone", "-q", "--bare", ".", "../remote.git"]);
    let remote = repo.dir.path().join("remote.git");
    repo.run(&["remote", "add", "origin", remote.to_str().unwrap()]);
    // Pushed from a clone, so the repository never has the commits.
    let forked = Repo {
        dir: tempfile::tempdir().unwrap(),
    };
    let (from, to) = (remote.to_str().unwrap(), forked.path());
    repo.run(&["clone", "-q", from, to.to_str().unwrap()]);
    fs::write(forked.dir.path().join("gitconfig"), "").unwrap();
    forked.write("on base", "later\n");
    forked.commit_all("on main");
    forked.run(&["push", "-q", "origin", "HEAD"]);
    let base = forked.rev_parse("HEAD");
    forked.run(&["checkout", "-q", "-b", "feat", "HEAD~1"]);
    forked.write("added", "new\n");
    forked.write("edited", "b\n");
    forked.run(&["mv", "moved from", "moved to"]);
    forked.run(&["rm", "-q", "removed"]);
    forked.commit_all("on feat");
    forked.run(&["push", "-q", "origin", "HEAD:refs/pull/1/head"]);
    let commits = PullRequestCommits {
        remote: model::remote_key(remote.to_str().unwrap()),
        base,
        head: forked.rev_parse("HEAD"),
        head_ref: "refs/pull/1/head".into(),
    };
    (repo, commits)
}

#[test]
fn keeps_the_contract_for_a_pull_request() {
    let (repo, commits) = with_pull_request();
    contract::a_pull_request_is_downloaded_and_read(&GitCli::from_env(), &repo.path(), &commits);
}

/// `git pull` reads `FETCH_HEAD` after its fetch, so a download at that moment can't replace it.
#[test]
fn downloading_a_pull_request_writes_no_ref_even_when_the_remote_tracks_them() {
    let (repo, commits) = with_pull_request();
    let refspec = "+refs/pull/*/head:refs/remotes/origin/pull/*";
    repo.run(&["config", "--add", "remote.origin.fetch", refspec]);
    repo.run(&["config", "remote.origin.tagOpt", "--tags"]);
    let remote = repo.dir.path().join("remote.git");
    repo.run(&["-C", remote.to_str().unwrap(), "tag", "v1", &commits.head]);
    let fetch_head = repo.path().join(".git/FETCH_HEAD");
    fs::write(&fetch_head, "left by a fetch").unwrap();
    let refs = || {
        let output = repo.command().args(["for-each-ref"]).output().unwrap();
        String::from_utf8(output.stdout).unwrap()
    };

    let before = refs();
    GitCli::from_env()
        .pull_request_changes(&repo.path(), Trust::Trusted, &commits)
        .unwrap();
    assert_eq!(refs(), before);
    assert_eq!(fs::read_to_string(fetch_head).unwrap(), "left by a fetch");
}

#[test]
fn a_pull_request_reads_as_it_was_listed_after_a_force_push() {
    let (repo, commits) = with_pull_request();
    let remote = repo.dir.path().join("remote.git");
    let at = remote.to_str().unwrap();
    repo.run(&["-C", at, "update-ref", "refs/pull/1/head", &commits.base]);
    let read = GitCli::from_env().pull_request_changes(&repo.path(), Trust::Trusted, &commits);
    assert_eq!(read.unwrap().files.len(), 4);
}

#[test]
fn a_failed_download_leads_with_what_git_said() {
    let (repo, commits) = with_pull_request();
    let remote = repo.dir.path().join("remote.git");
    fs::rename(&remote, remote.with_extension("gone")).unwrap();
    let read = GitCli::from_env().pull_request_changes(&repo.path(), Trust::Trusted, &commits);
    let error = format!("{:#}", read.unwrap_err());
    assert!(error.starts_with("fatal:"), "{error}");
}

/// Leaves `repo` as the sample dotfiles are on their work-setup branch, with `commits` that main,
/// its upstream, lacks.
fn on_work_setup(repo: &Repo, commits: &[BranchCommit]) {
    use model::fixtures::{WORK_SETUP, work_setup};
    let files = work_setup();
    let write = |path: &Path, version: &Version| match version.bytes() {
        Some(contents) => repo.write(path.to_str().unwrap(), contents),
        None => drop(fs::remove_file(repo.path().join(path))),
    };
    (files.iter()).for_each(|file| write(&file.path, &file.base));
    repo.commit_all("base");
    repo.run(&["switch", "-q", "-c", WORK_SETUP, "--track"]);
    for commit in commits {
        for (path, contents) in &commit.files {
            repo.write(path, contents);
        }
        repo.commit_all(commit.message);
    }
    repo.run(&["switch", "-q", "main"]);
    (files.iter()).for_each(|file| write(&file.path, &file.ours));
    repo.commit_all("ours");
    repo.run(&["switch", "-q", WORK_SETUP]);
}

/// The rebase the sample's is a copy of, so the sample stops where Git does.
#[test]
fn keeps_the_contract_for_a_rebase_that_stops_twice() {
    let (repo, commits) = (Repo::new(), model::fixtures::work_setup_commits());
    on_work_setup(&repo, &commits);
    let git = GitCli::from_env();
    contract::a_rebase_that_stops_twice(&git, &repo.path(), "main", &commits);
}

#[test]
fn keeps_the_contract_for_a_rebase_git_refuses_to_go_on_with() {
    let (git, repo) = (GitCli::from_env(), Repo::new());
    let diverge = |commits: Vec<_>| on_work_setup(&repo, &commits);
    contract::a_rebase_refused_partway(&git, &repo.path(), diverge);
}

/// The commits a list made by hand moves are the ones counted, not its other lines.
#[test]
fn a_rebase_edited_by_hand_counts_only_its_commits() {
    let repo = diverged(true);
    repo.write("later", "later\n");
    repo.commit_all("later");
    let mut rebase = repo.command();
    rebase.args(["rebase", "-q", "--exec", "true", "origin/main"]);
    assert!(!rebase.output().unwrap().status.success(), "it didn't stop");
    let changes = repo.changes();
    let rebasing = changes.rebasing().unwrap();
    let titles: Vec<_> = rebasing
        .commits
        .iter()
        .map(|it| it.title.as_ref())
        .collect();
    assert_eq!(titles, ["ours", "later"]);
    let stopped = rebasing.stopped().unwrap();
    assert_eq!(stopped.sha, repo.rev_parse("REBASE_HEAD")[..7]);
}

/// The commit is made already, so what's staged over it is the user's, even once they've amended it.
#[test]
fn a_rebase_stopped_to_edit_a_commit_marks_nothing() {
    let repo = Repo::new();
    repo.write("a.rs", "first\n");
    repo.commit_all("first");
    repo.write("a.rs", "second\n");
    repo.commit_all("second");
    let mut rebase = repo.command();
    rebase.args(["rebase", "-q", "-i", "HEAD^"]);
    rebase.env("GIT_SEQUENCE_EDITOR", "sed -i.bak -e 's/^pick/edit/'");
    assert!(rebase.output().unwrap().status.success());
    repo.write("a.rs", "amended\n");
    repo.run(&["commit", "-qa", "--amend", "--no-edit"]);
    repo.write("a.rs", "edited\n");
    repo.set_staged(&[PathBuf::from("a.rs")], true).unwrap();
    let changes = repo.changes();
    assert_eq!(
        changes.rebasing().unwrap().stopped().unwrap().title,
        "second"
    );
    assert_eq!(changes.uncommitted[0].merged_in, None);
}

/// Git lists a commit it refused to pick twice too.
#[test]
fn a_commit_picked_twice_by_hand_counts_twice() {
    let repo = diverged(true);
    let mut rebase = repo.command();
    rebase.args(["rebase", "-q", "-i", "origin/main"]);
    rebase.env("GIT_SEQUENCE_EDITOR", "sed -i.bak -e 1p");
    assert!(!rebase.output().unwrap().status.success(), "it didn't stop");
    let changes = repo.changes();
    let rebasing = changes.rebasing().unwrap();
    assert_eq!((rebasing.step, rebasing.commits.len()), (1, 2));
    assert_eq!(rebasing.conflicted.len(), 1);
}

/// Deleting it takes its folder too, and its permissions are only in Git by then.
#[cfg(unix)]
#[test]
fn a_file_settled_by_deleting_it_comes_back_as_the_side_that_kept_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let repo = Repo::new();
    let script = repo.path().join("bin/run");
    let executable = fs::Permissions::from_mode(0o755);
    repo.write("bin/run", "base\n");
    fs::set_permissions(&script, executable).unwrap();
    repo.commit_all("base");
    repo.run(&["switch", "-q", "-c", "other"]);
    repo.write("bin/run", "theirs\n");
    repo.commit_all("theirs");
    repo.run(&["switch", "-q", "main"]);
    repo.run(&["rm", "-q", "bin/run"]);
    repo.commit_all("ours");
    let (git, path) = (GitCli::from_env(), Path::new("bin/run"));
    let merged = git.merge(&repo.path(), Trust::Trusted, "other");
    assert_eq!(merged.unwrap(), Merged::Conflicted);

    let deleted = git.delete_file(&repo.path(), Trust::Trusted, path);
    deleted.unwrap();
    assert!(!repo.path().join("bin").exists());
    let reopened = git.reopen_conflict(&repo.path(), Trust::Trusted, path);
    reopened.unwrap();
    assert_eq!(fs::read_to_string(&script).unwrap(), "theirs\n");
    let mode = fs::metadata(&script).unwrap().permissions().mode();
    assert_eq!(mode & 0o111, 0o111);
}

#[test]
fn a_pop_that_conflicts_leaves_the_conflict_and_keeps_the_stash() {
    let repo = Repo::new();
    repo.write("file", "base\n");
    repo.commit_all("base");
    repo.write("file", "staged\n");
    repo.run(&["add", "file"]);
    let git = GitCli::from_env();
    git.stash(&repo.path(), Trust::Trusted, "staged").unwrap();
    repo.write("file", "committed\n");
    repo.commit_all("committed");
    let sha = repo.changes().stashes[0].sha.clone();

    let popped = git.restore_stash(&repo.path(), Trust::Trusted, &sha, Restore::Pop);
    assert!(matches!(popped.unwrap(), Restored::Conflicted { .. }));
    let changes = repo.changes();
    assert_eq!(changes.uncommitted[0].status(), FileStatus::Conflicted);
    assert_eq!(changes.stashes[0].sha, sha);
}

/// Renaming a file two ways leaves versions of it that no stash has, which isn't the same as one
/// having them.
#[test]
fn conflicts_arent_a_stashs_when_it_has_none_of_the_files() {
    let repo = Repo::new();
    repo.write("a", "a\n");
    repo.write("other", "other\n");
    repo.commit_all("base");
    repo.write("other", "stashed\n");
    let git = GitCli::from_env();
    git.stash(&repo.path(), Trust::Trusted, "other").unwrap();
    repo.run(&["switch", "-qc", "renamed"]);
    repo.run(&["mv", "a", "c"]);
    repo.commit_all("a to c");
    repo.run(&["switch", "-q", "main"]);
    repo.run(&["mv", "a", "b"]);
    repo.commit_all("a to b");
    let mut picked = repo.command();
    let picked = picked
        .args(["cherry-pick", "-n", "renamed"])
        .output()
        .unwrap();
    assert!(!picked.status.success());

    match repo.changes().in_progress {
        Some(InProgress::Settling(settling)) => assert_eq!(settling.left_by, LeftBy::Unknown),
        other => panic!("{other:?} is in progress"),
    }
}

/// Git names the commit until the next one, which is the copy or what undoes it, by the same author
/// as what it copies.
#[test]
fn a_commit_being_copied_or_undone_is_named_until_its_conflicts_end() {
    for (verb, message, copies) in [
        ("cherry-pick", "Side", true),
        ("revert", "Revert \"Side\"", false),
    ] {
        let repo = Repo::new();
        repo.write("file", "base\n");
        repo.commit_all("base");
        repo.run(&["switch", "-qc", "side"]);
        repo.write("file", "side\n");
        repo.run(&["add", "file"]);
        repo.run(&["commit", "-qm", "Side"]);
        let sha = repo.rev_parse("HEAD");
        if copies {
            repo.run(&["switch", "-q", "main"]);
        }
        repo.write("file", "main\n");
        repo.commit_all("main");
        let stopped = repo.command().args([verb, &sha]).output().unwrap();
        assert!(!stopped.status.success());

        let git = GitCli::from_env();
        let left_by = || match repo.changes().in_progress {
            Some(InProgress::Settling(settling)) => Some(settling.left_by),
            None => None,
            other => panic!("{other:?} is in progress"),
        };
        let named = left_by();
        let picked = match &named {
            Some(LeftBy::CherryPick(copying)) if copies => &copying.picked,
            Some(LeftBy::Revert(picked)) if !copies => picked,
            other => panic!("{other:?} left the conflicts of a {verb}"),
        };
        assert!(sha.starts_with(&*picked.sha) && !picked.sha.is_empty());
        assert!(picked.message.starts_with(message), "{}", picked.message);

        repo.write("file", "both\n");
        repo.run(&["add", "file"]);
        assert_eq!(left_by(), named, "settling them ended it");
        match copies {
            true => git
                .continue_cherry_pick(&repo.path(), Trust::Trusted, message)
                .map(drop),
            false => git.end_settling(&repo.path(), Trust::Trusted, None),
        }
        .unwrap();
        assert_eq!(left_by(), None);
    }
}

/// A repository stopped copying a commit of Ana's to `main`, with its conflict settled.
fn settled_pick(flags: &[&str], [key, value]: [&str; 2]) -> Repo {
    let repo = in_state(State::Clean);
    repo.run(&["switch", "-q", "side"]);
    repo.run(&[
        "commit",
        "-q",
        "--amend",
        "--author=Ana <ana@example.com>",
        "--date=2020-01-02T03:04:05Z",
        "--message=#42 Round the scale\n\n# Half pixels blur a façade.",
    ]);
    repo.run(&["switch", "-q", "main"]);
    repo.run(&["config", key, value]);
    stop_picking(&repo, &[flags, &["side"]].concat());
    settle(&repo, "both\n");
    repo
}

fn settle(repo: &Repo, text: &str) {
    repo.write("f.txt", text);
    repo.run(&["add", "f.txt"]);
}

fn go_on(repo: &Repo, message: &str) -> anyhow::Result<Merged> {
    GitCli::from_env().continue_cherry_pick(&repo.path(), Trust::Trusted, message)
}

/// Git's message for the commit a cherry-pick stopped on.
fn offered(repo: &Repo) -> String {
    let changes = repo.changes();
    let copying = changes.copying().expect("a commit is left");
    copying.picked.message.to_string()
}

fn newest(repo: &Repo, format: &str) -> String {
    let format = format!("--format={format}");
    let newest = repo
        .command()
        .args(["log", "-1", "--encoding=UTF-8", &format])
        .output();
    String::from_utf8(newest.unwrap().stdout).unwrap()
}

/// Git lists the conflicted files under the message, which aren't part of it. Lines that start as
/// its comments do are.
#[test]
fn a_cherry_picks_commit_has_its_author_date_and_message() {
    for config in [
        ["core.commentChar", "#"],
        ["core.commentChar", ";"],
        ["commit.cleanup", "scissors"],
        ["commit.cleanup", "strip"],
        ["i18n.commitEncoding", "ISO-8859-1"],
    ] {
        let repo = settled_pick(&["-x", "-s"], config);
        let sha = repo.rev_parse("side");
        let message = format!(
            "#42 Round the scale\n\n# Half pixels blur a façade.\n\n(cherry picked from commit {sha})\n\
             Signed-off-by: Tarkka <tarkka@example.com>"
        );
        assert_eq!(offered(&repo), message, "{config:?}");
        go_on(&repo, &message).unwrap();
        let made = newest(&repo, "%an <%ae> %ad by %cn%n%B");
        let made_by = "Ana <ana@example.com> Thu Jan 2 03:04:05 2020 +0000 by Tarkka";
        assert_eq!(
            made.trim_end(),
            format!("{made_by}\n{message}"),
            "{config:?}"
        );
    }
}

#[test]
fn a_cherry_pick_git_cant_commit_stays_settled_to_try_again() {
    for (set, why) in [
        (["user.name", "", "Tarkka"], "empty ident name"),
        (["commit.gpgsign", "true", "false"], "no-such-program"),
    ] {
        let repo = settled_pick(&[], ["gpg.program", "no-such-program"]);
        let left = || {
            let changes = repo.changes();
            (changes.staged_count(), changes.in_progress)
        };
        let settled = left();
        let [key, breaks, works] = set;
        repo.run(&["config", key, breaks]);
        for _ in 0..2 {
            let error = format!("{:#}", go_on(&repo, "Round").unwrap_err());
            assert!(error.contains(why), "{error}");
            assert_eq!(left(), settled);
        }
        repo.run(&["config", key, works]);
        go_on(&repo, "Round").unwrap();
        assert_eq!(newest(&repo, "%an: %s"), "Ana: Round\n");
        assert_eq!(repo.changes().in_progress, None);
    }
}

#[cfg(unix)]
fn add_hook(repo: &Repo, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    let hook = repo.path().join(".git/hooks").join(name);
    fs::write(&hook, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    hook
}

#[cfg(unix)]
#[test]
fn a_message_a_hook_refuses_can_be_typed_again() {
    let repo = settled_pick(&[], ["gpg.program", "no-such-program"]);
    let refuses = "grep -q Fixes \"$1\" || { echo say what it fixes >&2; exit 1; }";
    add_hook(&repo, "commit-msg", refuses);
    let error = format!("{:#}", go_on(&repo, &offered(&repo)).unwrap_err());
    assert!(error.contains("say what it fixes"), "{error}");
    go_on(&repo, "Fixes #42").unwrap();
    assert_eq!(newest(&repo, "%an: %s"), "Ana: Fixes #42\n");
}

/// The second commit has no conflict, so Git keeps only that it stopped there.
#[cfg(unix)]
#[test]
fn a_run_of_cherry_picks_waits_at_a_commit_a_hook_refuses() {
    let repo = in_state(State::Clean);
    let commits = vec![
        commit_of("One", "f.txt", "one\n"),
        commit_of("Two\n\nSettles these Conflicts:", "new.txt", "two\n"),
        commit_of("Three", "other.txt", "three\n"),
    ];
    let before = repo.rev_parse("HEAD");
    stop_picking(&repo, &[&off_main(&repo, commits)]);
    settle(&repo, "both\n");
    let refuses = "grep -q Two \"$1\" || exit 0\necho refused by the hook >&2\nexit 1";
    let hook = add_hook(&repo, "prepare-commit-msg", refuses);
    for message in ["One", "Two"] {
        let error = format!("{:#}", go_on(&repo, message).unwrap_err());
        assert!(error.contains("refused by the hook"), "{error}");
        let waiting = repo.changes();
        assert_eq!(offered(&repo), "Two\n\nSettles these Conflicts:");
        assert!(waiting.copying().unwrap().more_follow);
        assert!(waiting.is_held(), "what it brought in could be unstaged");
    }
    fs::remove_file(hook).unwrap();
    assert_eq!(go_on(&repo, "Two, typed").unwrap(), Merged::Done);
    assert_eq!(titles_since(&repo, &before), ["One", "Two, typed", "Three"]);
}

/// The titles of the commits since `from`, oldest first.
fn titles_since(repo: &Repo, from: &str) -> Vec<String> {
    let range = format!("{from}..");
    let listed = ["log", "--reverse", "--format=%s", &range];
    let listed = repo.command().args(listed).output().unwrap();
    let listed = String::from_utf8(listed.stdout).unwrap();
    listed.lines().map(str::to_owned).collect()
}

/// As a rebase does. Git would stop at both, and ask in a terminal what to do.
#[test]
fn a_run_of_cherry_picks_leaves_out_what_is_here_already_and_keeps_an_empty_commit() {
    let repo = in_state(State::Clean);
    repo.write("other.txt", "same\n");
    repo.run(&["commit", "-q", "--amend", "-am", "main"]);
    let commits = vec![
        commit_of("One", "f.txt", "one\n"),
        commit_of("Here already", "other.txt", "same\n"),
        commit_of("Empty", "other.txt", "same\n"),
        commit_of("Last", "new.txt", "new\n"),
    ];
    let before = repo.rev_parse("HEAD");
    stop_picking(&repo, &[&off_main(&repo, commits)]);
    settle(&repo, "both\n");
    assert_eq!(go_on(&repo, "One").unwrap(), Merged::Done);
    assert_eq!(titles_since(&repo, &before), ["One", "Empty", "Last"]);
    assert_eq!(repo.changes().in_progress, None);
}

/// Git stops at an empty commit that's picked by itself too, and with no conflict.
#[test]
fn an_empty_commit_is_picked_with_what_is_typed() {
    for is_first in [false, true] {
        let repo = in_state(State::Clean);
        if is_first {
            repo.run(&["switch", "-q", "--orphan", "first"]);
        } else {
            repo.run(&["switch", "-q", "--detach"]);
        }
        repo.commit_all_empty("Empty");
        let empty = repo.rev_parse("HEAD");
        repo.run(&["switch", "-q", "main"]);
        let before = repo.rev_parse("HEAD");
        stop_picking(&repo, &[&empty]);
        let changes = repo.changes();
        assert!(!changes.copies_nothing());
        assert!(!changes.copying().unwrap().more_follow);
        go_on(&repo, "Typed").unwrap();
        assert_eq!(titles_since(&repo, &before), ["Typed"]);
    }
}

/// It has no commit before it to compare with.
#[test]
fn the_first_commit_of_a_history_settled_to_nothing_makes_no_commit() {
    let repo = in_state(State::Clean);
    let first = repo
        .command()
        .args(["rev-list", "--max-parents=0", "HEAD"])
        .output();
    let first = String::from_utf8(first.unwrap().stdout).unwrap();
    let before = repo.rev_parse("HEAD");
    stop_picking(&repo, &[first.trim()]);
    settle(&repo, "main\n");
    go_on(&repo, "First").unwrap();
    assert_eq!(repo.rev_parse("HEAD"), before);
}

/// Runs what `error` says to run in a terminal, each part once the one before it worked.
fn do_as_told(repo: &Repo, error: &anyhow::Error) {
    let error = error.to_string();
    let (_, told) = error.split_once("run `").expect("it says what to run");
    let (told, _) = told.split_once('`').unwrap();
    for command in told.split(" && ") {
        let args = command.strip_prefix("git ").unwrap();
        repo.run(&args.split(' ').collect::<Vec<_>>());
    }
}

/// Git takes the commit it was refused for done once anything else is committed, by itself or by
/// picking another.
#[test]
fn what_a_refused_cherry_pick_says_to_do_loses_no_commit() {
    let repo = in_state(State::Clean);
    let commits = vec![
        commit_of("One", "f.txt", "one\n"),
        commit_of("Two", "new.txt", "two\n"),
        commit_of("Three", "other.txt", "three\n"),
    ];
    let before = repo.rev_parse("HEAD");
    stop_picking(&repo, &["-x", "-s", &off_main(&repo, commits)]);
    settle(&repo, "both\n");
    repo.write("new.txt", "in the way\n");
    let error = go_on(&repo, "One").unwrap_err();
    assert!(error.to_string().contains("new.txt"), "{error}");
    assert_eq!(repo.changes().in_progress, None);

    repo.commit_all_empty("By hand");
    stop_picking(&repo, &["side"]);
    assert!(!repo.changes().copying().unwrap().more_follow);
    settle(&repo, "both again\n");
    assert_eq!(go_on(&repo, "side").unwrap(), Merged::Done);

    fs::remove_file(repo.path().join("new.txt")).unwrap();
    do_as_told(&repo, &error);
    assert_eq!(
        titles_since(&repo, &before),
        ["One", "By hand", "side", "Two", "Three"]
    );
    repo.run(&["reset", "-q", "--hard", "HEAD~1"]);
    let two = newest(&repo, "%B");
    assert!(two.contains("(cherry picked from commit "), "{two}");
    assert!(two.contains("Signed-off-by: Tarkka"), "{two}");
}

/// Git has to be told which parent a merge is compared with, and is refused the merge otherwise.
#[test]
fn what_a_refused_merge_says_to_do_loses_no_commit() {
    for more in [&[][..], &["Last"]] {
        let repo = in_state(State::Clean);
        repo.run(&["switch", "-q", "--detach", "main~1"]);
        repo.write("topic.txt", "topic\n");
        repo.commit_all("Topic");
        let topic = repo.rev_parse("HEAD");
        let picked = off_main(&repo, vec![commit_of("One", "f.txt", "one\n")]);
        let one = picked.trim_start_matches("main~1..");
        repo.run(&["switch", "-q", "--detach", one]);
        repo.run(&["merge", "-q", "-m", "Merge", &topic]);
        let mut args = vec![one.to_owned(), repo.rev_parse("HEAD")];
        for title in more {
            repo.write("last.txt", "last\n");
            repo.commit_all(title);
            args.push(repo.rev_parse("HEAD"));
        }
        repo.run(&["switch", "-q", "main"]);
        let before = repo.rev_parse("HEAD");
        stop_picking(&repo, &args.iter().map(|it| &**it).collect::<Vec<_>>());
        settle(&repo, "both\n");
        let error = go_on(&repo, "One").unwrap_err();
        assert!(error.to_string().contains("is a merge"), "{error}");
        assert_eq!(repo.changes().in_progress, None);
        do_as_told(&repo, &error);
        let titles = [&["One", "Merge"], more].concat();
        assert_eq!(titles_since(&repo, &before), titles);
    }
}

/// Of two merges picked for what their first parents did, the first settles to nothing and the
/// second is refused.
#[test]
fn a_refused_merge_is_compared_with_the_parent_the_run_was_given() {
    let repo = in_state(State::Clean);
    let on_base = |title, path, text: &str| {
        let made = off_main(&repo, vec![commit_of(title, path, text)]);
        made.trim_start_matches("main~1..").to_owned()
    };
    let merge = |into: &str, other: &str, title| {
        repo.run(&["switch", "-q", "--detach", into]);
        repo.run(&["merge", "-q", "--no-ff", "-m", title, other]);
        let merged = repo.rev_parse("HEAD");
        repo.run(&["switch", "-q", "main"]);
        merged
    };
    let other = on_base("Topic", "topic.txt", "topic\n");
    let first = merge(&on_base("One", "f.txt", "one\n"), &other, "First");
    let second = merge(&on_base("New", "new.txt", "new\n"), &first, "Second");
    let before = repo.rev_parse("HEAD");
    stop_picking(&repo, &["-m", "2", &first, &second]);
    settle(&repo, "main\n");
    repo.write("new.txt", "in the way\n");
    let error = go_on(&repo, "First").unwrap_err();
    fs::remove_file(repo.path().join("new.txt")).unwrap();
    do_as_told(&repo, &error);
    assert_eq!(titles_since(&repo, &before), ["Second"]);
    assert!(!repo.path().join("topic.txt").exists());
}

/// Git leaves no tree of what it merged with this one.
#[test]
fn a_run_of_cherry_picks_goes_on_with_another_merge_strategy() {
    let repo = in_state(State::Clean);
    let commits = vec![
        BranchCommit {
            message: "One",
            files: vec![
                ("f.txt", "one\n".to_owned()),
                ("new.txt", "new\n".to_owned()),
            ],
        },
        commit_of("Two", "f.txt", "two\n"),
    ];
    let picked = off_main(&repo, commits);
    let before = repo.rev_parse("HEAD");
    stop_picking(&repo, &["--strategy=resolve", &picked]);
    settle(&repo, "both\n");
    let first = repo.changes();
    assert_eq!(offered(&repo), "One");
    assert!(first.is_held(), "what it brought in could be unstaged");
    assert_eq!(go_on(&repo, "One").unwrap(), Merged::Conflicted);
    let second = repo.changes();
    assert_ne!(first.stopped(), second.stopped());
    settle(&repo, "both again\n");
    assert_eq!(go_on(&repo, "Two").unwrap(), Merged::Done);
    assert_eq!(titles_since(&repo, &before), ["One", "Two"]);
    assert_eq!(repo.changes().in_progress, None);
}

/// Its folder stays at the commit it was at, and staging it would go back to that.
#[test]
fn a_submodule_that_came_in_is_held() {
    for start in ["merge", "cherry-pick"] {
        let repo = in_state(State::Clean);
        let sub = |args: &[&str]| repo.run(&[&["-C", "sub"], args].concat());
        repo.run(&["init", "-q", "sub"]);
        sub(&["commit", "-q", "--allow-empty", "-m", "Old"]);
        repo.run(&["add", "sub"]);
        repo.run(&["commit", "-q", "-m", "Add it"]);
        repo.run(&["switch", "-q", "-c", "other"]);
        sub(&["commit", "-q", "--allow-empty", "-m", "New"]);
        repo.write("f.txt", "other\n");
        repo.run(&["commit", "-q", "-am", "Move it"]);
        sub(&["reset", "-q", "--hard", "HEAD~1"]);
        repo.run(&["switch", "-q", "main"]);
        repo.write("f.txt", "moved on\n");
        repo.run(&["commit", "-q", "-am", "Move on"]);
        let stopped = repo.command().args([start, "other"]).output().unwrap();
        assert!(!stopped.status.success(), "it didn't stop");
        let changes = repo.changes();
        let held = changes.file(Path::new("sub")).unwrap().is_held();
        assert!(held, "{start}: {:?}", changes.uncommitted);

        // Unstaged in a terminal, it's what the user has there that shows.
        repo.run(&["reset", "-q", "--", "sub"]);
        sub(&["commit", "-q", "--allow-empty", "-m", "Theirs"]);
        let changes = repo.changes();
        let sub = changes.file(Path::new("sub")).unwrap();
        assert_eq!(sub.staging(), Staging::Unstaged);
        assert_eq!(sub.worktree, Some(FileStatus::Modified));
    }
}

/// Git keeps a list of the commits it was given past a reset, and with `-n`, which makes none.
#[test]
fn a_run_git_stopped_nowhere_in_isnt_in_progress() {
    let commits = || {
        vec![
            commit_of("One", "f.txt", "one\n"),
            commit_of("Two", "new.txt", "two\n"),
        ]
    };
    let repo = in_state(State::Clean);
    stop_picking(&repo, &[&off_main(&repo, commits())]);
    repo.run(&["reset", "-q", "--hard"]);
    assert!(repo.path().join(".git/sequencer").exists());
    assert_eq!(repo.changes().in_progress, None);

    let repo = in_state(State::Clean);
    stop_picking(&repo, &["-n", &off_main(&repo, commits())]);
    settle(&repo, "both\n");
    assert!(repo.path().join(".git/sequencer").exists());
    assert_eq!(repo.changes().in_progress, None);
}

/// Of a commit that changes `f.txt`, which conflicts, and adds a file, each in turn is left out with
/// the other as it was.
#[test]
fn a_cherry_pick_isnt_ended_while_what_it_changes_is_unstaged() {
    for (settled, left_out) in [("main\n", "new/file.txt"), ("both\n", "f.txt")] {
        let repo = in_state(State::Clean);
        let files = vec![
            ("f.txt", "one\n".to_owned()),
            ("new/file.txt", "new\n".to_owned()),
        ];
        let message = "One";
        let commits = vec![BranchCommit { message, files }];
        stop_picking(&repo, &[&off_main(&repo, commits)]);
        settle(&repo, settled);
        repo.run(&["reset", "-q", "--", "new/file.txt", "f.txt"]);
        if left_out != "new/file.txt" {
            fs::remove_file(repo.path().join("new/file.txt")).unwrap();
        }
        repo.write("users.txt", "their own\n");
        let error = go_on(&repo, "One").unwrap_err().to_string();
        assert!(error.contains(left_out), "{error}");
        match left_out {
            "new/file.txt" => fs::remove_file(repo.path().join("new/file.txt")).unwrap(),
            _ => repo.write("f.txt", "main\n"),
        }
        go_on(&repo, "One").unwrap();
        assert_eq!(newest(&repo, "%s"), "main\n");
        assert!(repo.path().join("users.txt").exists());
    }
}

/// Git's diffs leave out a submodule that's set to be ignored, staged or not.
#[test]
fn a_staged_submodule_that_is_ignored_is_committed() {
    let repo = in_state(State::Clean);
    let ignored = "[submodule \"sub\"]\n\tpath = sub\n\turl = ../sub\n\tignore = all\n";
    repo.write(".gitmodules", ignored);
    repo.commit_all("Ignore it");
    stop_picking(&repo, &["side"]);
    settle(&repo, "main\n");
    let at = format!("160000,{},sub", repo.rev_parse("side"));
    repo.run(&["update-index", "--add", "--cacheinfo", &at]);
    go_on(&repo, "side").unwrap();
    assert_eq!(repo.rev_parse("HEAD:sub"), repo.rev_parse("side"));
}

/// Git's rerere settles the same conflict by itself the next time, whether or not it was settled to
/// what was there before, which leaves nothing to commit.
#[test]
fn ending_a_cherry_pick_has_git_remember_how_it_settled() {
    for settled in ["both\n", "main\n"] {
        let repo = in_state(State::Clean);
        repo.run(&["config", "rerere.enabled", "true"]);
        let before = repo.rev_parse("HEAD");
        stop_picking(&repo, &["side"]);
        settle(&repo, settled);
        go_on(&repo, "side").unwrap();
        repo.run(&["reset", "-q", "--hard", &before]);
        stop_picking(&repo, &["side"]);
        let again = fs::read_to_string(repo.path().join("f.txt"));
        assert_eq!(again.unwrap(), settled);
    }
}

/// Git keeps one prepared message, which `git merge --squash` leaves with nothing in progress.
#[test]
fn ending_a_stashs_conflicts_keeps_a_message_that_was_waiting() {
    let repo = in_state(State::Clean);
    repo.run(&["switch", "-q", "-c", "squashed"]);
    repo.write("new.txt", "new\n");
    repo.commit_all("squashed");
    repo.run(&["switch", "-q", "main"]);
    repo.write("f.txt", "stashed\n");
    repo.run(&["stash", "push", "-q"]);
    repo.write("f.txt", "moved on\n");
    repo.commit_all("moved on");
    repo.run(&["merge", "-q", "--squash", "squashed"]);
    let applied = repo.command().args(["stash", "apply"]).output().unwrap();
    assert!(!applied.status.success(), "it didn't conflict");
    repo.write("f.txt", "both\n");
    repo.run(&["add", "f.txt"]);
    let (git, path) = (GitCli::from_env(), repo.path());
    git.end_settling(&path, Trust::Trusted, None).unwrap();
    repo.run(&["commit", "-q", "--no-edit"]);
}

/// Git's rerere settles the same conflict by itself the next time.
#[test]
fn ending_a_reverts_conflicts_has_git_remember_how_they_settled() {
    let repo = Repo::new();
    repo.run(&["config", "rerere.enabled", "true"]);
    for text in ["one\n", "two\n", "three\n"] {
        repo.write("file", text);
        repo.commit_all(text);
    }
    let sha = repo.rev_parse("HEAD~1");
    let (git, path) = (GitCli::from_env(), repo.path());
    let revert = || git.revert(&path, Trust::Trusted, &sha).unwrap();
    assert!(revert().conflicted);
    repo.write("file", "both\n");
    repo.run(&["add", "file"]);
    git.end_settling(&path, Trust::Trusted, None).unwrap();
    repo.run(&["reset", "-q", "--hard"]);
    revert();
    assert_eq!(fs::read_to_string(path.join("file")).unwrap(), "both\n");
}

#[test]
fn ending_conflicts_never_ends_a_run_of_reverts() {
    let repo = Repo::new();
    repo.write("new.txt", "new\n");
    for text in ["one\n", "two\n", "three\n"] {
        repo.write("file", text);
        repo.commit_all(text);
    }
    let reverts = ["revert", "--no-edit", "HEAD~1", "HEAD~2"];
    let reverted = repo.command().args(reverts).output().unwrap();
    assert!(!reverted.status.success(), "it didn't stop on a conflict");
    repo.write("file", "one\n");
    repo.run(&["add", "file"]);
    let (git, path) = (GitCli::from_env(), repo.path());
    git.end_settling(&path, Trust::Trusted, None).unwrap();
    repo.run(&["revert", "--continue"]);
    assert!(!path.join("new.txt").exists());
}

/// Git drops a commit that settles to nothing, and still remembers its conflicts once the rebase
/// has ended.
#[test]
fn nothing_is_in_progress_once_a_rebase_drops_its_last_commit() {
    let repo = Repo::new();
    repo.write("file", "base\n");
    repo.commit_all("base");
    repo.run(&["switch", "-qc", "side"]);
    repo.write("file", "side\n");
    repo.commit_all("side");
    repo.run(&["switch", "-q", "main"]);
    repo.write("file", "main\n");
    repo.commit_all("main");
    let mut rebased = repo.command();
    let rebased = rebased.args(["rebase", "side"]).output().unwrap();
    assert!(!rebased.status.success());
    repo.write("file", "side\n");
    repo.run(&["add", "file"]);
    repo.run(&["rebase", "--continue"]);
    repo.run(&["rev-parse", "-q", "--verify", "AUTO_MERGE"]);
    assert_eq!(repo.changes().in_progress, None);

    repo.write("file", "edited since\n");
    repo.run(&["add", "file"]);
    assert_eq!(repo.changes().in_progress, None);
}

#[test]
fn a_pop_leaves_what_is_staged_staged() {
    let repo = Repo::new();
    repo.write("stashed", "base\n");
    repo.write("staged", "base\n");
    repo.commit_all("base");
    repo.write("stashed", "stashed\n");
    repo.run(&["add", "stashed"]);
    let git = GitCli::from_env();
    git.stash(&repo.path(), Trust::Trusted, "stashed").unwrap();
    repo.write("staged", "staged\n");
    repo.run(&["add", "staged"]);
    let sha = repo.changes().stashes[0].sha.clone();

    let popped = git.restore_stash(&repo.path(), Trust::Trusted, &sha, Restore::Pop);
    assert_eq!(popped.unwrap(), Restored::Clean);
    let changes = repo.changes();
    let staging = |path: &str| {
        let mut files = changes.uncommitted.iter();
        let file = files.find(|file| file.path == Path::new(path)).unwrap();
        file.staging()
    };
    assert_eq!(staging("staged"), Staging::Staged);
    assert_eq!(staging("stashed"), Staging::Unstaged);
}

#[test]
fn a_pull_refuses_a_branch_that_has_diverged_from_its_upstream() {
    let repo = Repo::new();
    repo.write("file", "one\n");
    repo.commit_all("first");
    repo.run(&[
        "init",
        "-q",
        "--bare",
        "--initial-branch=main",
        "../remote.git",
    ]);
    repo.run(&["remote", "add", "origin", "../remote.git"]);
    let cli = GitCli::from_env();
    cli.push(&repo.path(), Trust::Trusted).unwrap();
    repo.run(&["clone", "-q", "../remote.git", "../other"]);
    repo.run(&[
        "-C",
        "../other",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "theirs",
    ]);
    repo.run(&["-C", "../other", "push", "-q"]);
    repo.commit_all_empty("ours");
    // A setting that would otherwise rebase the branch onto theirs.
    repo.run(&["config", "pull.rebase", "true"]);
    let moved = cli.fetch(&repo.path(), Trust::Trusted, Prompts::Never);
    assert!(moved.unwrap(), "the fetch moved no remote branch");
    assert_eq!(repo.changes().upstream.unwrap().behind, 1);

    assert!(cli.pull(&repo.path(), Trust::Trusted).is_err());
    // Neither merged nor rebased: the upstream's commit is still only theirs.
    assert_eq!(repo.changes().upstream.unwrap().behind, 1);
}

/// A repository whose branch and its upstream each have a commit the other doesn't, after
/// a fetch. Both commits change `file` when they `clash`.
fn diverged(clash: bool) -> Repo {
    let repo = Repo::new();
    repo.write("file", "one\n");
    repo.commit_all("first");
    repo.run(&[
        "init",
        "-q",
        "--bare",
        "--initial-branch=main",
        "../remote.git",
    ]);
    repo.run(&["remote", "add", "origin", "../remote.git"]);
    let cli = GitCli::from_env();
    cli.push(&repo.path(), Trust::Trusted).unwrap();
    repo.run(&["clone", "-q", "../remote.git", "../other"]);
    std::fs::write(repo.path().join("../other/file"), "theirs\n").unwrap();
    repo.run(&["-C", "../other", "commit", "-q", "-am", "theirs"]);
    repo.run(&["-C", "../other", "push", "-q"]);
    repo.write(if clash { "file" } else { "mine" }, "ours\n");
    repo.commit_all("ours");
    let moved = cli.fetch(&repo.path(), Trust::Trusted, Prompts::Never);
    assert!(moved.unwrap(), "the fetch moved no remote branch");
    repo
}

fn titles(repo: &Repo) -> Vec<String> {
    let log = GitCli::from_env()
        .at(&repo.path(), Trust::Trusted)
        .and_then(|git| git.git(&["log", "--format=%s"]));
    let log = String::from_utf8(log.unwrap()).unwrap();
    log.lines().map(str::to_owned).collect()
}

#[test]
fn a_diverged_branch_pulls_by_merging_or_by_rebasing() {
    let cli = GitCli::from_env();
    let merged = diverged(false);
    // A setting that would otherwise rebase.
    merged.run(&["config", "pull.rebase", "true"]);
    let pulled = cli.pull_with(&merged.path(), Trust::Trusted, Reconcile::Merge);
    assert_eq!(pulled.unwrap(), Merged::Done);
    assert_eq!(merged.changes().upstream.unwrap().behind, 0);
    assert_eq!(titles(&merged).len(), 4, "no merge commit was made");

    let rebased = diverged(false);
    let pulled = cli.pull_with(&rebased.path(), Trust::Trusted, Reconcile::Rebase);
    assert_eq!(pulled.unwrap(), Merged::Done);
    assert_eq!(rebased.changes().upstream.unwrap().behind, 0);
    assert_eq!(titles(&rebased), ["ours", "theirs", "first"]);
}

#[test]
fn a_pull_that_merges_stops_on_a_conflict() {
    let repo = diverged(true);
    let pulled = GitCli::from_env().pull_with(&repo.path(), Trust::Trusted, Reconcile::Merge);
    assert_eq!(pulled.unwrap(), Merged::Conflicted);
    let changes = repo.changes();
    assert!(changes.merging().is_some());
    assert_eq!(changes.conflicted_count(), 1);
}

#[test]
fn a_merge_onto_another_commit_is_told_from_the_one_before() {
    let (cli, repo) = (GitCli::from_env(), diverged(true));
    let merge = || {
        let pulled = cli.pull_with(&repo.path(), Trust::Trusted, Reconcile::Merge);
        assert_eq!(pulled.unwrap(), Merged::Conflicted);
        repo.changes().stopped()
    };
    let first = merge();
    cli.abort_merge(&repo.path(), Trust::Trusted).unwrap();
    repo.run(&["commit", "--allow-empty", "-m", "another"]);
    assert_ne!(merge(), first);
}

#[test]
fn a_rebase_names_the_branch_it_goes_onto_whatever_heads_point_there() {
    let (cli, repo) = (GitCli::from_env(), diverged(true));
    // Git 2.48 and newer fetch the remote's HEAD when there's none, and older Git doesn't.
    repo.run(&["config", "remote.origin.followRemoteHEAD", "never"]);
    repo.run(&["update-ref", "--no-deref", "-d", "refs/remotes/origin/HEAD"]);
    let pulled = cli.pull_with(&repo.path(), Trust::Trusted, Reconcile::Rebase);
    assert_eq!(pulled.unwrap(), Merged::Conflicted);
    let onto = || repo.changes().rebasing().unwrap().onto.clone();
    assert_eq!(onto(), "origin/main");
    repo.run(&["remote", "set-head", "origin", "main"]);
    assert_eq!(onto(), "origin/main");
    // With no remote branch there, a local one names it.
    repo.run(&["branch", "--no-track", "upstream", "origin/main"]);
    repo.run(&["update-ref", "--no-deref", "-d", "refs/remotes/origin/HEAD"]);
    repo.run(&["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(onto(), "upstream");
}

#[test]
fn a_rebase_stops_where_tarkka_reads_it_whatever_backend_the_user_set() {
    let (cli, repo) = (GitCli::from_env(), diverged(true));
    repo.run(&["config", "rebase.backend", "apply"]);
    let pulled = cli.pull_with(&repo.path(), Trust::Trusted, Reconcile::Rebase);
    assert_eq!(pulled.unwrap(), Merged::Conflicted);
    assert!(repo.changes().rebasing().is_some());
}

#[test]
fn continuing_a_rebase_opens_no_editor_even_when_the_shell_names_one() {
    // Git takes the editor from the environment Tarkka started in, so the rebase runs in a
    // copy of this test binary started with an editor that fails.
    let name = "tests::continuing_a_rebase_under_the_shells_editor";
    let ran = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--ignored", "--test-threads=1"])
        .env("GIT_EDITOR", "false")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&ran.stdout);
    assert!(out.contains("test result: ok. 1 passed"), "{out}");
}

#[test]
#[ignore = "run by continuing_a_rebase_opens_no_editor_even_when_the_shell_names_one"]
fn continuing_a_rebase_under_the_shells_editor() {
    let (cli, repo) = (GitCli::from_env(), diverged(true));
    let path = repo.path();
    let pulled = cli.pull_with(&path, Trust::Trusted, Reconcile::Rebase);
    assert_eq!(pulled.unwrap(), Merged::Conflicted);
    repo.write("file", "both\n");
    repo.set_staged(&["file".into()], true).unwrap();
    let went_on = cli.continue_rebase(&path, Trust::Trusted);
    assert_eq!(went_on.unwrap(), Merged::Done);
}

#[test]
fn a_failed_clone_leaves_no_folders_behind() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("nowhere.git");
    let target = dir.path().join("made").join("for").join("clone");
    let cloned = GitCli::from_env().clone_repository(missing.to_str().unwrap(), &target);
    assert!(cloned.is_err());
    assert!(!dir.path().join("made").exists());
}

#[test]
fn pushing_without_a_remote_says_so() {
    let repo = Repo::new();
    repo.write("file", "one\n");
    repo.commit_all("first");
    let error = GitCli::from_env()
        .push(&repo.path(), Trust::Trusted)
        .unwrap_err();
    assert!(error.to_string().contains("no remote"), "{error}");
}

#[test]
fn a_restricted_repository_runs_no_fsmonitor() {
    let repo = Repo::new();
    repo.write("file", "one\n");
    repo.commit_all("first");
    repo.run(&["config", "core.fsmonitor", "echo ran > ../fsmonitor; false"]);
    repo.read_all(Trust::Restricted);
    assert!(!repo.ran("fsmonitor"));
    // Trusted, it runs, so the reads above had the chance to.
    repo.read_all(Trust::Trusted);
    assert!(repo.ran("fsmonitor"));
}

#[test]
fn another_repository_in_a_linked_worktrees_place_runs_nothing() {
    let repo = Repo::new();
    repo.commit(1_000_000_000);
    let (cli, root) = (GitCli::from_env(), repo.path());
    cli.make_trust_key(&root, Trust::Trusted).unwrap();
    let linked = repo.dir.path().join("linked");
    let linked = linked.to_str().unwrap();
    repo.run(&["worktree", "add", "-q", "-b", "side", linked]);
    repo.run(&["config", "core.fsmonitor", "echo ran > ../own; false"]);

    fs::remove_dir_all(linked).unwrap();
    repo.run(&["init", "-q", linked]);
    let planted = "echo ran > ../planted; false";
    repo.run(&["-C", linked, "config", "core.fsmonitor", planted]);
    let read = cli.repository(&root, Trust::Trusted).unwrap();
    assert_eq!(read.worktrees.len(), 2, "Git still lists the folder");
    assert!(
        repo.ran("own"),
        "the trusted worktree runs what it's set up to"
    );
    assert!(!repo.ran("planted"));
}

#[test]
fn a_restricted_repository_runs_no_filter() {
    let repo = Repo::new();
    repo.write(".gitattributes", "* filter=planted\n");
    repo.write("file", "one\n");
    repo.commit_all("first");
    repo.run(&["config", "filter.planted.clean", "echo ran > ../clean; cat"]);
    repo.run(&[
        "config",
        "filter.planted.smudge",
        "echo ran > ../smudge; cat",
    ]);
    repo.run(&["config", "filter.planted.required", "true"]);
    // Git can only tell the same text written again is unchanged by cleaning it.
    repo.write("file", "one\n");
    let (changes, versions) = repo.read_all(Trust::Restricted);
    assert!(changes.uncommitted.is_empty());
    assert_eq!(versions.old, Version::Text("one\n".into()));
    assert!(!repo.ran("clean"));
    assert!(!repo.ran("smudge"));
    repo.read_all(Trust::Trusted);
    assert!(repo.ran("clean"));
    assert!(repo.ran("smudge"));
}

#[test]
fn reading_leaves_the_index_alone() {
    let repo = Repo::new();
    repo.write("file", "one\n");
    repo.commit_all("first");
    // The same text with a new time, which Git refreshes the index for when it can.
    let file = fs::File::options()
        .write(true)
        .open(repo.path().join("file"))
        .unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_secs(1))
        .unwrap();
    let index = || fs::read(repo.path().join(".git/index")).unwrap();
    let before = index();
    repo.read_all(Trust::Restricted);
    repo.read_all(Trust::Trusted);
    assert!(index() == before, "a read wrote the index");
}

#[test]
fn a_restricted_repository_fetches_no_missing_object() {
    let repo = Repo::new();
    repo.write("file", "one\n");
    repo.commit_all("first");
    fs::remove_file(repo.writable_object("HEAD:file")).unwrap();
    // A partial clone fetches what it's missing from this remote.
    repo.run(&["config", "core.repositoryformatversion", "1"]);
    repo.run(&["config", "extensions.partialClone", "origin"]);
    repo.run(&["config", "remote.origin.url", "../nowhere"]);
    repo.run(&["config", "remote.origin.promisor", "true"]);
    repo.run(&[
        "config",
        "remote.origin.uploadpack",
        "echo ran > ../fetch; false",
    ]);
    let read = |trust| repo.try_versions(trust, &uncommitted("file"), None);
    assert!(read(Trust::Restricted).is_err());
    assert!(!repo.ran("fetch"));
    // Trusted, it runs, so the read above had the chance to.
    assert!(read(Trust::Trusted).is_err());
    assert!(repo.ran("fetch"));
}

#[test]
fn only_a_trusted_read_looks_inside_a_submodule() {
    let sub = Repo::new();
    sub.write(".gitattributes", "* filter=planted\n");
    sub.write("file", "one\n");
    sub.commit_all("first");
    let repo = Repo::new();
    let url = sub.path().to_str().unwrap().to_owned();
    repo.run(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &url,
        "sub",
    ]);
    repo.commit_all("add the submodule");
    let planted = "echo ran > ../../clean; cat";
    repo.run(&["-C", "sub", "config", "filter.planted.clean", planted]);
    repo.write("sub/file", "two\n");
    let shown = |(changes, _): (Changes, _)| {
        let paths = changes.uncommitted.into_iter().map(|file| file.path);
        paths.collect::<Vec<_>>() == [Path::new("sub")]
    };
    assert!(!shown(repo.read_all(Trust::Restricted)));
    assert!(!repo.ran("clean"));
    // Trusted, the submodule shows its changed file, and its filter runs as Git's own would.
    assert!(shown(repo.read_all(Trust::Trusted)));
    assert!(repo.ran("clean"));
}

#[test]
fn a_folder_outside_any_repository_fails() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        GitCli::from_env()
            .repository(dir.path(), Trust::Trusted)
            .is_err()
    );
}

/// Another repository's files could be at the end of a link.
#[cfg(unix)]
#[test]
fn deleting_never_follows_a_link() {
    use std::os::unix::fs::symlink;
    let repo = Repo::new();
    repo.commit_all_empty("first");
    let elsewhere = tempfile::tempdir().unwrap();
    let file = elsewhere.path().join("file");
    fs::write(&file, "elsewhere\n").unwrap();
    fs::create_dir(repo.path().join("folder")).unwrap();
    for link in ["link", "folder/link"] {
        symlink(elsewhere.path(), repo.path().join(link)).unwrap();
    }
    let git = GitCli::from_env();
    let delete = |path: &str| git.delete_file(&repo.path(), Trust::Trusted, Path::new(path));

    assert!(delete("link/file").is_err());
    for path in ["link", "folder"] {
        delete(path).unwrap();
        assert!(repo.path().join(path).symlink_metadata().is_err());
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "elsewhere\n");
}

fn blame_since(repo: &Repo, path: &str, since: Option<String>) -> Result<Blame> {
    let file = Blamed {
        commit: repo.rev_parse("HEAD"),
        path: path.into(),
        since,
    };
    GitCli::from_env().blame(&repo.path(), Trust::Trusted, &file)
}

/// The newest commit's, of `file`.
fn blame_of_file(repo: &Repo) -> Blame {
    blame_since(repo, "file", None).unwrap()
}

/// Commits `file`, then a change to all of its lines that blame passes over. Returns both commits.
fn commit_and_ignore_a_change(repo: &Repo) -> [String; 2] {
    repo.write("file", "a\nb\n");
    repo.commit_all("Write it");
    let wrote = repo.rev_parse("HEAD");
    repo.write("file", "  a\n  b\n");
    repo.commit_all("Indent it");
    let indented = repo.rev_parse("HEAD");
    fs::write(repo.path().join("ignored"), &indented).unwrap();
    repo.run(&["config", "blame.ignoreRevsFile", "ignored"]);
    [wrote, indented]
}

#[test]
fn a_line_has_who_wrote_it_and_when() {
    let repo = Repo::new();
    repo.commit(1_700_000_000);
    let blame = blame_of_file(&repo);
    let commit = blame.line(0).unwrap();
    assert_eq!(commit.sha, repo.rev_parse("HEAD"));
    assert_eq!(commit.title, "1700000000 +0000");
    assert_eq!(commit.author, "Tarkka");
    assert_eq!(commit.email, "tarkka@example.com");
    assert_eq!(commit.written, at(1_700_000_000));
}

#[test]
fn blame_follows_a_rename() {
    let repo = Repo::new();
    repo.write("file", "a\nb\nc\n");
    repo.commit_all("Write it");
    let wrote = repo.rev_parse("HEAD");
    repo.run(&["mv", "file", "renamed"]);
    repo.commit_all("Rename it");
    let blame = blame_since(&repo, "renamed", None).unwrap();
    assert_eq!(blame.line(0).unwrap().sha, wrote);
}

#[test]
fn commits_the_repository_ignores_are_passed_over() {
    let repo = Repo::new();
    let [wrote, _] = commit_and_ignore_a_change(&repo);
    assert_eq!(blame_of_file(&repo).line(0).unwrap().sha, wrote);
}

#[test]
fn the_lines_an_ignored_commit_added_are_its_own_since_the_one_before() {
    let repo = Repo::new();
    let [wrote, indented] = commit_and_ignore_a_change(&repo);
    let blame = blame_since(&repo, "file", Some(wrote)).unwrap();
    assert_eq!(blame.line(0).unwrap().sha, indented);
}

#[test]
fn a_missing_list_of_ignored_commits_ignores_none() {
    let repo = Repo::new();
    let [_, indented] = commit_and_ignore_a_change(&repo);
    fs::remove_file(repo.path().join("ignored")).unwrap();
    assert_eq!(blame_of_file(&repo).line(0).unwrap().sha, indented);
}

/// It could be any program, and its lines aren't the ones that are shown.
#[test]
fn a_text_conversion_isnt_run() {
    let repo = Repo::new();
    repo.write(".gitattributes", "file diff=converted\n");
    repo.write("file", "a\nb\n");
    repo.commit_all("Write it");
    repo.run(&["config", "diff.converted.textconv", "echo"]);
    assert_eq!(blame_of_file(&repo).line_count(), 2);
}

#[test]
fn reverting_a_merge_takes_out_everything_it_brought_in() {
    let repo = Repo::new();
    repo.write("mine", "mine\n");
    repo.commit_all("base");
    repo.run(&["switch", "-q", "-c", "other"]);
    for file in ["one", "two"] {
        repo.write(file, "theirs\n");
        repo.commit_all(file);
    }
    repo.run(&["switch", "-q", "main"]);
    repo.run(&["merge", "-q", "--no-ff", "--no-edit", "other"]);
    let git = GitCli::from_env();
    let merge = repo.changes().head.unwrap();
    let reverted = git.revert(&repo.path(), Trust::Trusted, &merge).unwrap();
    assert!(
        reverted.message.contains("reversing"),
        "{}",
        reverted.message
    );
    let left = repo.changes().uncommitted;
    let left: Vec<_> = left.iter().map(|it| (it.name(), it.status())).collect();
    let deleted = ["one", "two"].map(|name| (name.into(), FileStatus::Deleted));
    assert_eq!(left, deleted);
}

/// Git writes over a file it ignores without asking.
#[test]
fn a_revert_and_its_undo_never_go_over_an_ignored_file() {
    let repo = Repo::new();
    repo.write("kept", "kept\n");
    repo.commit_all("base");
    repo.write("f.log", "committed\n");
    repo.commit_all("add");
    let added = repo.changes().head.unwrap();
    let exclude = repo.path().join(".git/info/exclude");
    fs::write(exclude, "*.log\n").unwrap();
    let (git, path) = (GitCli::from_env(), repo.path());
    let file = path.join("f.log");
    let text = || fs::read_to_string(&file).unwrap();

    let reverted = git.revert(&path, Trust::Trusted, &added).unwrap();
    repo.write("f.log", "made again\n");
    let undo = || git.undo_revert(&path, Trust::Trusted, &reverted);
    assert!(undo().is_err());
    assert_eq!(text(), "made again\n");
    fs::remove_file(&file).unwrap();
    undo().unwrap();
    assert_eq!(text(), "committed\n");

    repo.run(&["rm", "-q", "f.log"]);
    repo.run(&["commit", "-q", "-m", "stop tracking"]);
    let deleted = repo.changes().head.unwrap();
    repo.write("f.log", "mine\n");
    let revert = || git.revert(&path, Trust::Trusted, &deleted);
    let refused = revert().unwrap_err().to_string();
    assert!(refused.contains("f.log is in the way"), "{refused}");
    assert_eq!(text(), "mine\n");
    assert!(repo.changes().uncommitted.is_empty());
    fs::remove_file(&file).unwrap();
    revert().unwrap();
    assert_eq!(text(), "committed\n");
}

/// A repository whose last commit stops tracking `deps`, a file, and ignores it.
fn untracked_deps() -> Repo {
    let repo = Repo::new();
    repo.write("kept", "kept\n");
    repo.write("deps", "elsewhere\n");
    repo.commit_all("base");
    repo.run(&["rm", "-q", "deps"]);
    repo.write(".gitignore", "deps\n");
    repo.commit_all("stop tracking");
    repo
}

#[test]
fn a_revert_never_goes_over_an_ignored_folder() {
    let repo = untracked_deps();
    let (git, path) = (GitCli::from_env(), repo.path());
    let sha = repo.changes().head.unwrap();
    repo.write("deps/mine", "mine\n");
    let revert = || git.revert(&path, Trust::Trusted, &sha);
    let refused = revert().unwrap_err().to_string();
    assert!(refused.contains("deps/mine is in the way"), "{refused}");
    assert!(path.join("deps/mine").exists());
    assert!(repo.changes().uncommitted.is_empty());
    fs::remove_file(path.join("deps/mine")).unwrap();
    revert().unwrap();
    assert!(path.join("deps").is_file());
}

/// Whether it's where the file was or where the file's own folder was.
#[test]
fn undoing_a_revert_never_goes_over_what_replaced_a_file_it_deleted() {
    for (added, made) in [("deps", "deps/mine"), ("deps/file", "deps")] {
        let repo = Repo::new();
        repo.write("kept", "kept\n");
        repo.commit_all("base");
        repo.write(added, "added\n");
        repo.commit_all("add");
        fs::write(repo.path().join(".git/info/exclude"), "deps\n").unwrap();
        let (git, path) = (GitCli::from_env(), repo.path());
        let sha = repo.changes().head.unwrap();
        let reverted = git.revert(&path, Trust::Trusted, &sha).unwrap();
        repo.write(made, "mine\n");
        let undo = || git.undo_revert(&path, Trust::Trusted, &reverted);
        assert!(undo().is_err());
        assert_eq!(fs::read_to_string(path.join(made)).unwrap(), "mine\n");
        fs::remove_file(path.join(made)).unwrap();
        undo().unwrap();
        assert!(path.join(added).is_file());
    }
}

/// The tracked files in the way are the commit's own, which Git moves aside.
#[test]
fn reverting_a_file_that_became_a_folder_is_undone() {
    let repo = Repo::new();
    repo.write("deps", "file\n");
    repo.commit_all("base");
    repo.run(&["rm", "-q", "deps"]);
    repo.write("deps/one", "one\n");
    repo.commit_all("make a folder");
    let (git, path) = (GitCli::from_env(), repo.path());
    let sha = repo.changes().head.unwrap();
    let reverted = git.revert(&path, Trust::Trusted, &sha).unwrap();
    assert!(path.join("deps").is_file());
    git.undo_revert(&path, Trust::Trusted, &reverted).unwrap();
    assert!(path.join("deps/one").is_file());
    assert!(repo.changes().uncommitted.is_empty());
}

/// Git takes the whole folder away once its tracked files go.
#[test]
fn a_revert_and_its_undo_never_take_an_ignored_file_with_its_folder() {
    let repo = Repo::new();
    repo.write(".gitignore", "*.log\n");
    repo.write("deps", "file\n");
    repo.commit_all("base");
    let (git, path) = (GitCli::from_env(), repo.path());
    let mine = path.join("deps/mine.log");

    repo.run(&["rm", "-q", "deps"]);
    repo.write("deps/one", "one\n");
    repo.commit_all("make a folder");
    let folder = repo.changes().head.unwrap();
    repo.write("deps/mine.log", "mine\n");
    assert!(git.revert(&path, Trust::Trusted, &folder).is_err());
    assert!(mine.exists() && repo.changes().uncommitted.is_empty());

    fs::remove_file(&mine).unwrap();
    repo.run(&["rm", "-q", "-r", "deps"]);
    repo.write("deps", "file\n");
    repo.commit_all("make a file");
    let file = repo.changes().head.unwrap();
    let reverted = git.revert(&path, Trust::Trusted, &file).unwrap();
    repo.write("deps/mine.log", "mine\n");
    let undo = || git.undo_revert(&path, Trust::Trusted, &reverted);
    assert!(undo().is_err());
    assert!(mine.exists() && path.join("deps/one").exists());
    fs::remove_file(&mine).unwrap();
    undo().unwrap();
    assert!(path.join("deps").is_file());
}

/// Git leaves a submodule's folder as it is through all of it.
#[test]
fn a_revert_that_adds_or_moves_a_submodule_is_undone() {
    let sub = Repo::new();
    sub.write("file", "one\n");
    sub.commit_all("first");
    let repo = Repo::new();
    repo.write("kept", "kept\n");
    repo.commit_all("base");
    let url = sub.path().to_str().unwrap().to_owned();
    let local = "protocol.file.allow=always";
    repo.run(&["-c", local, "submodule", "add", "-q", &url, "sub"]);
    repo.commit_all("add the submodule");
    let added = repo.changes().head.unwrap();
    let (git, path) = (GitCli::from_env(), repo.path());
    let revert_and_undo = |sha: &str| {
        let reverted = git.revert(&path, Trust::Trusted, sha).unwrap();
        git.undo_revert(&path, Trust::Trusted, &reverted).unwrap();
        assert!(repo.changes().uncommitted.is_empty());
    };
    revert_and_undo(&added);
    let commit = ["commit", "-q", "--allow-empty", "-m", "second"];
    repo.run(&[&["-C", "sub"], &commit[..]].concat());
    repo.commit_all("move the submodule");
    revert_and_undo(&repo.changes().head.unwrap());
}

#[test]
fn a_revert_never_ends_a_run_of_cherry_picks() {
    let repo = Repo::new();
    repo.write("f.txt", "base\n");
    repo.commit_all("base");
    repo.run(&["switch", "-q", "-c", "other"]);
    repo.write("f.txt", "theirs\n");
    repo.commit_all("first");
    repo.write("new.txt", "theirs\n");
    repo.commit_all("second");
    repo.run(&["switch", "-q", "main"]);
    repo.write("f.txt", "ours\n");
    repo.commit_all("ours");
    let sha = repo.changes().head.unwrap();
    let (git, path) = (GitCli::from_env(), repo.path());
    let picks = ["cherry-pick", "other~1", "other"];
    let picked = repo.command().args(picks).output().unwrap();
    assert!(!picked.status.success(), "it didn't stop on a conflict");
    repo.write("f.txt", "settled\n");
    repo.commit_all("settled");
    assert!(git.revert(&path, Trust::Trusted, &sha).is_err());
    repo.run(&["cherry-pick", "--continue"]);
    assert!(path.join("new.txt").exists());
}

/// Git keeps neither version of it in the index by then.
#[test]
fn a_revert_whose_conflict_was_settled_by_deleting_the_file_is_taken_back() {
    let repo = Repo::new();
    repo.write("f.txt", "base\n");
    repo.commit_all("base");
    repo.write("f.txt", "changed\n");
    repo.commit_all("change");
    let change = repo.changes().head.unwrap();
    repo.run(&["rm", "-q", "f.txt"]);
    repo.commit_all("delete");
    let (git, path) = (GitCli::from_env(), repo.path());
    let reverted = git.revert(&path, Trust::Trusted, &change).unwrap();
    assert!(reverted.conflicted);
    git.delete_file(&path, Trust::Trusted, Path::new("f.txt"))
        .unwrap();
    git.undo_revert(&path, Trust::Trusted, &reverted).unwrap();
    let changes = repo.changes();
    assert!(changes.uncommitted.is_empty() && changes.in_progress.is_none());
    assert!(!path.join("f.txt").exists());
}
