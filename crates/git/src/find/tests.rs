use std::fs;

use model::{GitBackend as _, Trust};

use super::*;

/// A `git` in `folder` that fails to report its version. On Unix it's a link to `false`, which
/// starts and exits with an error. On Windows it's a file that isn't a program.
fn broken_git(folder: &Path) -> PathBuf {
    let path = git_in(folder);
    #[cfg(unix)]
    std::os::unix::fs::symlink("/usr/bin/false", &path).unwrap();
    #[cfg(windows)]
    fs::write(&path, "not a program").unwrap();
    path
}

fn real_git() -> Git {
    GitCli::from_env().finder.git().unwrap()
}

fn too_old(path: &str) -> GitProblem {
    GitProblem::TooOld {
        path: path.into(),
        version: GitVersion::new(2, 34, 1),
    }
}

#[test]
fn reads_the_version_from_each_platforms_build() {
    let read = |printed| parse_version(printed).map(|version| version.to_string());
    assert_eq!(read("git version 2.43.0\n").as_deref(), Some("2.43"));
    assert_eq!(
        read("git version 2.39.5 (Apple Git-154)\n").as_deref(),
        Some("2.39.5")
    );
    assert_eq!(
        read("git version 2.47.1.windows.2\n").as_deref(),
        Some("2.47.1")
    );
    assert_eq!(read("git version 2.48.0.rc1").as_deref(), Some("2.48"));
    assert_eq!(read("git version 2.50").as_deref(), Some("2.50"));
    assert_eq!(read("hub version 2.14.2"), None);
    assert_eq!(read("git version"), None);
}

#[test]
fn a_git_older_than_the_minimum_is_too_old() {
    let path = "/usr/bin/git";
    let GitVersion { major, minor, .. } = GitVersion::MINIMUM;
    let printed = |minor| format!("git version {major}.{minor}.0\n");
    assert!(matches!(
        judge(path.into(), &printed(minor - 1)),
        Err(GitProblem::TooOld { .. })
    ));
    assert!(judge(path.into(), &printed(minor)).is_ok());
    assert!(matches!(
        judge(path.into(), "not git"),
        Err(GitProblem::Broken { .. })
    ));
}

#[test]
fn only_absolute_folders_on_the_path_are_searched_and_each_once() {
    let folder = env::temp_dir();
    let relative = ["", ".", "bin"].map(PathBuf::from);
    let path = env::join_paths(relative.into_iter().chain([folder.clone(), folder.clone()]));
    let found = candidates(&path.unwrap());
    assert_eq!(found[0], git_in(&folder));
    assert!(found.iter().all(|candidate| candidate.is_absolute()));
    let listed = found
        .iter()
        .filter(|candidate| **candidate == git_in(&folder));
    assert_eq!(listed.count(), 1);
    assert!(
        candidates(OsStr::new(""))
            .iter()
            .all(|candidate| candidate.is_absolute())
    );
}

#[test]
fn the_first_git_new_enough_wins_and_otherwise_the_first_problem() {
    let broken = || broken(PathBuf::from("/opt/git"), "it exited with code 1".into());
    assert_eq!(
        first_usable([Err(too_old("/usr/bin/git")), Err(broken())]),
        Err(too_old("/usr/bin/git"))
    );
    let git = real_git();
    assert_eq!(first_usable([Err(broken()), Ok(git.clone())]), Ok(git));
    assert_eq!(first_usable([]), Err(GitProblem::Missing));
}

#[test]
fn a_file_that_isnt_a_program_is_skipped_on_unix_and_broken_on_windows() {
    let folder = tempfile::tempdir().unwrap();
    let fake = git_in(folder.path());
    fs::write(&fake, "not a program").unwrap();
    let found = find(std::slice::from_ref(&fake)).unwrap_err();
    if cfg!(unix) {
        assert_eq!(found, GitProblem::Missing);
    } else {
        assert!(matches!(found, GitProblem::Broken { path, .. } if path == fake));
    }
}

#[test]
fn every_call_fails_with_the_problem_when_git_is_missing_or_broken() {
    let folder = tempfile::tempdir().unwrap();
    let missing = GitCli::looking_in(vec![git_in(folder.path())]);
    let error = missing
        .repository(folder.path(), Trust::Trusted)
        .unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&GitProblem::Missing));

    let broken = GitCli::looking_in(vec![broken_git(folder.path())]);
    let error = broken
        .changes(
            folder.path(),
            Trust::Trusted,
            model::Earlier::up_to(0),
            None,
        )
        .unwrap_err();
    assert!(
        matches!(error.downcast_ref(), Some(GitProblem::Broken { .. })),
        "{error:#}"
    );
}

/// A link to the real Git puts one where there was none.
#[cfg(unix)]
#[test]
fn a_problem_stands_until_git_is_looked_for_again() {
    use std::os::unix::fs::symlink;

    let folder = tempfile::tempdir().unwrap();
    let path = git_in(folder.path());
    let finder = Finder::new(vec![path.clone()]);
    assert_eq!(finder.git(), Err(GitProblem::Missing));
    symlink(real_git().path, &path).unwrap();
    assert_eq!(finder.git(), Err(GitProblem::Missing));
    assert_eq!(finder.look_again().unwrap().path, path);

    let later = folder.path().join("later");
    let impatient = Finder {
        recheck: Duration::ZERO,
        ..Finder::new(vec![git_in(&later)])
    };
    assert_eq!(impatient.git(), Err(GitProblem::Missing));
    fs::create_dir(&later).unwrap();
    symlink(&path, git_in(&later)).unwrap();
    assert!(impatient.git().is_ok());
}

#[cfg(target_os = "macos")]
#[test]
fn what_git_runs_gets_the_install_folders_after_our_path() {
    let folder = tempfile::tempdir().unwrap();
    let cli = GitCli::from_env();
    let git = cli.at(folder.path(), Trust::Trusted).unwrap();
    let print_path = ["-c", "alias.path=!printf %s \"$PATH\"", "path"];
    let printed = String::from_utf8(git.git(&print_path).unwrap()).unwrap();
    let given: Vec<_> = env::split_paths(&printed).collect();
    let ours: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap()).collect();
    let last_of_ours = given.iter().rposition(|it| ours.contains(it)).unwrap();
    for folder in install_folders() {
        let added = given[last_of_ours..].contains(&folder);
        assert!(added || ours.contains(&folder), "{printed}");
    }
}
