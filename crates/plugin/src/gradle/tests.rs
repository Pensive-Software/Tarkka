use std::sync::atomic::{AtomicBool, Ordering};

use plugin_protocol::BuildFile;

use super::*;

/// A folder that looks like a JDK of `version`.
fn jdk(parent: &Path, version: &str) -> PathBuf {
    let home = parent.join(version);
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("release"),
        format!("IMPLEMENTOR=\"Someone\"\nJAVA_VERSION=\"{version}\"\n"),
    )
    .unwrap();
    home
}

fn uses(gradle: &str) -> String {
    format!(
        "distributionBase=GRADLE_USER_HOME\n\
         distributionUrl=https\\://services.gradle.org/distributions/gradle-{gradle}-bin.zip\n"
    )
}

#[test]
fn the_newest_jdk_that_runs_the_projects_gradle_is_chosen() {
    let folder = tempfile::tempdir().unwrap();
    let jdks = ["1.8.0_402", "11.0.2", "17.0.14", "21.0.8", "25.0.2", "27"]
        .map(|version| jdk(folder.path(), version));
    let chosen = |gradle: &str| {
        let jdk = jdk::choose(&uses(gradle), &jdks)?;
        Ok::<_, String>(jdk.file_name().unwrap().to_str().unwrap().to_owned())
    };
    assert_eq!(chosen("9.4.1").unwrap(), "25.0.2");
    assert_eq!(chosen("9.0.0").unwrap(), "21.0.8");
    assert_eq!(chosen("8.12").unwrap(), "21.0.8");
    assert_eq!(chosen("7.4-rc-1").unwrap(), "17.0.14");
    assert_eq!(chosen("6.8.3").unwrap(), "11.0.2");
    assert_eq!(
        chosen("4.10").unwrap_err(),
        "The project uses Gradle 4.10, which is too old for Tarkka to run."
    );
    // Gradle 9 itself needs 17.
    assert_eq!(
        jdk::choose(&uses("9.1.0"), &jdks[..2]).unwrap_err(),
        "The project uses Gradle 9.1, which runs on Java 17 to 25, and no JDK from 17 to 25 was \
         found on this machine."
    );
    // One from somewhere that doesn't say which it is.
    let custom = "distributionUrl=https\\://example.com/our-gradle.zip\n";
    assert_eq!(jdk::choose(custom, &jdks).unwrap(), jdks[4]);
}

#[test]
fn a_jdk_with_long_term_support_is_chosen_over_a_newer_one() {
    let folder = tempfile::tempdir().unwrap();
    let jdks = ["22.0.1", "21.0.8", "23", "17.0.14"].map(|version| jdk(folder.path(), version));
    assert_eq!(jdk::choose(&uses("8.12"), &jdks).unwrap(), jdks[1]);
    let others = [jdks[0].clone(), jdks[2].clone()];
    assert_eq!(jdk::choose(&uses("8.12"), &others).unwrap(), others[1]);
}

#[test]
fn of_two_jdks_as_new_the_first_is_chosen() {
    let folder = tempfile::tempdir().unwrap();
    let jdks = ["21.0.8", "21.0.2"].map(|version| jdk(folder.path(), version));
    assert_eq!(jdk::choose(&uses("8.12"), &jdks).unwrap(), jdks[0]);
}

#[test]
fn a_failed_builds_own_words_are_told() {
    let gradle = "Picked up JAVA_TOOL_OPTIONS: -Dx\n\nFAILURE: Build failed with an exception.\n\n\
                  * Where:\nBuild file 'build.gradle' line: 3\n\n* What went wrong:\n\
                  Could not find org.example:missing:1.\nRequired by:\n    root project\n\n\
                  * Try:\n> Run with --stacktrace\n\nBUILD FAILED in 2s\n";
    assert_eq!(
        what_went_wrong(gradle),
        "Could not find org.example:missing:1.\nRequired by:\n    root project"
    );
    let wrapper = "Picked up JAVA_TOOL_OPTIONS: -Dx\nDownloading gradle\n\nno network\n";
    assert_eq!(what_went_wrong(wrapper), "Downloading gradle\nno network");
    assert_eq!(what_went_wrong("\n"), "it failed without saying why");
    let long = "é".repeat(TOLD_OUTPUT);
    assert_eq!(what_went_wrong(&long).len(), TOLD_OUTPUT);
}

/// A worktree of files, and the build folder it's copied to.
struct Copying {
    _folder: tempfile::TempDir,
    mirror: Mirror,
}

impl Copying {
    fn new(files: &[&str]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (worktree, build) = (folder.path().join("worktree"), folder.path().join("build"));
        fs::create_dir_all(&build).unwrap();
        for file in files {
            let at = worktree.join(file);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, format!("{file} first")).unwrap();
        }
        Self {
            _folder: folder,
            mirror: Mirror {
                worktree,
                files: files.iter().map(PathBuf::from).collect(),
                build,
                inputs: vec![("files/model.gradle".into(), b"script".to_vec())],
            },
        }
    }

    fn copy(&self) {
        self.mirror.copy().unwrap();
    }

    fn project(&self) -> PathBuf {
        self.mirror.build.join("project")
    }

    fn read(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.project().join(file)).ok()
    }
}

#[test]
fn a_copy_follows_the_worktree_and_keeps_what_the_build_made() {
    let mut copying = Copying::new(&["build.gradle", "app/src/A.java", "old/B.java"]);
    copying.copy();
    assert_eq!(
        copying.read("app/src/A.java").unwrap(),
        "app/src/A.java first"
    );
    let files = copying.mirror.build.join("files");
    assert_eq!(
        fs::read_to_string(files.join("model.gradle")).unwrap(),
        "script"
    );
    // The build makes something, and changes a file of the project's own.
    fs::create_dir(copying.project().join("build")).unwrap();
    fs::write(copying.project().join("build/made.txt"), "made").unwrap();
    fs::write(copying.project().join("build.gradle"), "changed by a build").unwrap();
    // Then the worktree changes: one file is edited, one is removed, and Git ignores another.
    fs::write(
        copying.mirror.worktree.join("app/src/A.java"),
        "edited since",
    )
    .unwrap();
    copying.mirror.files.pop();
    copying.mirror.inputs = Vec::new();
    copying.copy();
    assert_eq!(copying.read("app/src/A.java").unwrap(), "edited since");
    assert_eq!(copying.read("build.gradle").unwrap(), "build.gradle first");
    assert_eq!(copying.read("build/made.txt").unwrap(), "made");
    // With its folder, which Gradle could take for a project's.
    assert!(!copying.project().join("old").exists());
    // What the last build was given isn't there for the next.
    assert!(!files.join("model.gradle").exists());
}

#[test]
fn a_file_that_became_a_folder_is_copied_as_one() {
    let mut copying = Copying::new(&["tools"]);
    copying.copy();
    fs::remove_file(copying.mirror.worktree.join("tools")).unwrap();
    fs::create_dir(copying.mirror.worktree.join("tools")).unwrap();
    fs::write(copying.mirror.worktree.join("tools/run"), "run").unwrap();
    copying.mirror.files = vec!["tools/run".into()];
    copying.copy();
    assert_eq!(copying.read("tools/run").unwrap(), "run");
}

/// The Gradle of `worktree`, with its folders in `cache`, run by this test executable.
fn gradle(worktree: &Path, cache: &Path, places: Places, files: ListFiles) -> Gradle {
    Gradle::new(
        worktree,
        &cache.join("builds"),
        "test".into(),
        crate::fixtures::host_command("fixtures::plugin_host"),
        places,
        cache.join("sandbox"),
        files,
    )
    .unwrap()
}

/// Every file in `folder`, but Gradle's and those it made.
fn every_file(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(next)? {
            let path = entry?.path();
            if !path.is_dir() {
                files.push(path.strip_prefix(folder)?.to_path_buf());
            } else if !path.ends_with(".gradle") && !path.ends_with("build") {
                folders.push(path);
            }
        }
    }
    Ok(files)
}

#[test]
fn the_copy_is_made_in_a_sandbox_which_a_link_leads_nowhere_new() {
    let folder = tempfile::tempdir().unwrap();
    let (worktree, outside) = (
        folder.path().join("worktree"),
        folder.path().join("outside"),
    );
    for made in [&worktree, &outside] {
        fs::create_dir(made).unwrap();
    }
    fs::create_dir(worktree.join("src")).unwrap();
    fs::write(worktree.join("src/A.java"), "class A {}").unwrap();
    let gradle = gradle(
        &worktree,
        folder.path(),
        Places::default(),
        Arc::new(every_file),
    );
    // As an earlier build could have left, to have Tarkka write outside its folder.
    let project = gradle.folders.build.join("project");
    fs::create_dir(&project).unwrap();
    sandbox::link_folder(&project.join("src"), &outside).unwrap();
    let copied = gradle.copy(vec![BuildFile {
        name: "model.gradle".into(),
        contents: b"script".to_vec(),
    }]);
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0, "{copied:?}");
    // Without the link, it's copied.
    fs::remove_dir(project.join("src"))
        .or_else(|_| fs::remove_file(project.join("src")))
        .unwrap();
    gradle.copy(Vec::new()).unwrap();
    assert_eq!(
        fs::read_to_string(project.join("src/A.java")).unwrap(),
        "class A {}"
    );
    let bad = gradle.copy(vec![BuildFile {
        name: "../model.gradle".into(),
        contents: Vec::new(),
    }]);
    assert!(bad.unwrap_err().to_string().contains("plain file name"));
}

#[test]
fn one_build_of_a_worktree_runs_at_a_time() {
    let folder = tempfile::tempdir().unwrap();
    let new = || {
        gradle(
            folder.path(),
            folder.path(),
            Places::default(),
            Arc::new(every_file),
        )
    };
    let (first, second) = (new(), new());
    let held = first.lock(&|| false).unwrap().unwrap();
    let asked = AtomicBool::new(false);
    // It waits, until its server stops.
    let waited = second.lock(&|| asked.swap(true, Ordering::Relaxed));
    assert!(waited.unwrap().is_none());
    drop(held);
    assert!(second.lock(&|| true).unwrap().is_some());
}

/// Runs on each JDK on this machine from 11 on, so on a machine without one it checks nothing.
#[test]
fn a_jvm_does_what_gradle_needs_in_the_sandbox() {
    let folder = tempfile::tempdir().unwrap();
    let worktree = folder.path().join("worktree");
    fs::create_dir(&worktree).unwrap();
    let probe = concat!(env!("CARGO_MANIFEST_DIR"), "/java-agent/test/Probe.java");
    fs::copy(probe, worktree.join("Probe.java")).unwrap();
    let places = Places::from_env();
    let jdks: Vec<_> = (places.find(FolderKind::Jdks).into_iter())
        .map(|jdk| jdk.path)
        .filter(|jdk| jdk::java_version(jdk).is_some_and(|version| version >= jdk::OLDEST))
        .collect();
    let gradle = gradle(&worktree, folder.path(), places, Arc::new(every_file));
    gradle.copy(Vec::new()).unwrap();
    for jdk in &jdks {
        // The command the wrapper is run with, with the probe in its place.
        let mut command = gradle.command(jdk, std::slice::from_ref(jdk), &[]);
        command.set_args([gradle.folders.build.join("project/Probe.java")]);
        let mut child = command.spawn().unwrap();
        if child.unreadable().contains(jdk) {
            continue;
        }
        let kept = Mutex::new(Vec::new());
        keep_end(child.stdout.take().unwrap(), &kept);
        let output = String::from_utf8_lossy(&kept.into_inner().unwrap()).into_owned();
        assert!(
            output.contains("probe: everything worked"),
            "{}: {output}",
            jdk.display()
        );
    }
}

/// Runs the Gradle project the variable `TARKKA_GRADLE_PROJECT` names, which downloads Gradle and
/// its libraries the first time, so only when asked. It keeps them in `TARKKA_GRADLE_CACHE`.
#[test]
#[ignore = "downloads Gradle, and needs a project and a JDK"]
fn a_real_project_builds_in_the_sandbox() {
    let named = |key: &str| PathBuf::from(std::env::var_os(key).expect(key));
    let (project, cache) = (named("TARKKA_GRADLE_PROJECT"), named("TARKKA_GRADLE_CACHE"));
    let gradle = gradle(&project, &cache, Places::from_env(), Arc::new(every_file));
    let script = "gradle.projectsLoaded { new File(System.getProperty('told')).text = 'ran' }";
    let call = host::RunGradle {
        files: vec![BuildFile {
            name: "tell.gradle".into(),
            contents: script.into(),
        }],
        args: [
            "--init-script",
            "{build}/files/tell.gradle",
            "-Dtold={build}/out/told.txt",
            "help",
        ]
        .map(Into::into)
        .into(),
    };
    gradle.run(call, &|| false).unwrap();
    let told = gradle.folders.build.join("out/told.txt");
    assert_eq!(fs::read_to_string(told).unwrap(), "ran");
}
