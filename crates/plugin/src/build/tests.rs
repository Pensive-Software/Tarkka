use std::{
    fs,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use plugin_protocol::{BuildFile, DownloadError};

use super::*;
use crate::{install, tests::once_let_go};

/// A folder that looks like a JDK of `version`.
fn jdk(parent: &Path, version: &str) -> Found {
    let home = parent.join(version);
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("release"),
        format!("IMPLEMENTOR=\"Someone\"\nJAVA_VERSION=\"{version}\"\n"),
    )
    .unwrap();
    Found {
        name: Some(version.to_owned()),
        path: home,
    }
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
        let jdk = jdk::for_gradle(&uses(gradle), &jdks, None)?;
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
        jdk::for_gradle(&uses("9.1.0"), &jdks[..2], None).unwrap_err(),
        "The project uses Gradle 9.1, which runs on Java 17 to 25, and no JDK of Java 17 to \
         25 was found on this machine."
    );
    // One from somewhere that doesn't say which it is.
    let custom = "distributionUrl=https\\://example.com/our-gradle.zip\n";
    assert_eq!(jdk::for_gradle(custom, &jdks, None).unwrap(), jdks[4].path);
}

#[test]
fn a_jdk_with_long_term_support_is_chosen_over_a_newer_one() {
    let folder = tempfile::tempdir().unwrap();
    let jdks = ["22.0.1", "21.0.8", "23", "17.0.14"].map(|version| jdk(folder.path(), version));
    assert_eq!(
        jdk::for_gradle(&uses("8.12"), &jdks, None).unwrap(),
        jdks[1].path
    );
    let others = [jdks[0].clone(), jdks[2].clone()];
    assert_eq!(
        jdk::for_gradle(&uses("8.12"), &others, None).unwrap(),
        others[1].path
    );
}

#[test]
fn of_two_jdks_as_new_the_first_is_chosen() {
    let folder = tempfile::tempdir().unwrap();
    let jdks = ["21.0.8", "21.0.2"].map(|version| jdk(folder.path(), version));
    assert_eq!(
        jdk::for_gradle(&uses("8.12"), &jdks, None).unwrap(),
        jdks[0].path
    );
}

#[test]
fn a_failed_builds_own_words_are_told() {
    let gradle = "Picked up JAVA_TOOL_OPTIONS: -Dx\n\nFAILURE: Build failed with an exception.\n\n\
                  * Where:\nBuild file 'build.gradle' line: 3\n\n* What went wrong:\n\
                  Could not find org.example:missing:1.\nRequired by:\n    root project\n\n\
                  * Try:\n> Run with --stacktrace\n\nBUILD FAILED in 2s\n";
    assert_eq!(
        gradle::what_went_wrong(gradle),
        "Could not find org.example:missing:1.\nRequired by:\n    root project"
    );
    let wrapper = "Picked up JAVA_TOOL_OPTIONS: -Dx\nDownloading gradle\n\nno network\n";
    assert_eq!(
        gradle::what_went_wrong(wrapper),
        "Downloading gradle\nno network"
    );
    let failure = |said: &str| match failed(said) {
        BuildError::Failed(why) => why,
        other => panic!("{other:?}"),
    };
    let silent = gradle::what_went_wrong("\n");
    assert_eq!(failure(&silent), "it failed without saying why");
    let long = "é".repeat(TOLD_OUTPUT);
    assert_eq!(failure(&long).len(), TOLD_OUTPUT);
}

#[test]
fn a_failed_maven_builds_errors_are_told_without_its_advice() {
    let output = "Picked up JAVA_TOOL_OPTIONS: -Dx\n[INFO] Scanning for projects...\n\
                  [ERROR] Failed to execute goal on project a: Could not find artifact b:c:1 -> [Help 1]\n\
                  [ERROR] \n\
                  [ERROR] To see the full stack trace of the errors, re-run Maven with the -e switch.\n\
                  [ERROR] Re-run Maven using the -X switch to enable full debug logging.\n\
                  [ERROR] For more information about the errors and possible solutions, read:\n\
                  [ERROR] [Help 1] http://cwiki.apache.org/confluence/x\n";
    assert_eq!(
        maven::what_went_wrong(output),
        "Failed to execute goal on project a: Could not find artifact b:c:1"
    );
    assert_eq!(
        maven::what_went_wrong("Error: Unable to access jarfile\n"),
        "Error: Unable to access jarfile"
    );
}

#[test]
fn a_maven_wrapper_says_which_maven_to_use() {
    let url = "https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/\
               apache-maven-3.9.9-bin.zip";
    let parsed = maven::Wrapper::parse(&format!(
        "wrapperVersion=3.3.2\ndistributionType=only-script\n\
         distributionUrl={}\ndistributionSha256Sum=ABC\n",
        url.replace(':', "\\:")
    ))
    .unwrap();
    assert_eq!(parsed.url, url);
    assert_eq!(parsed.version.unwrap(), "3.9.9");
    assert_eq!(parsed.sha256.unwrap(), "abc");
    let own = maven::Wrapper::parse("distributionUrl=https://example.com/our-maven.zip").unwrap();
    assert_eq!((own.version, own.sha256), (None, None));
    assert_eq!(maven::Wrapper::parse("wrapperVersion=3.3.2\n"), None);
}

#[test]
fn maven_runs_on_the_newest_jdk_with_long_term_support() {
    let folder = tempfile::tempdir().unwrap();
    let jdks = ["11.0.2", "21.0.8", "24.0.1"].map(|version| jdk(folder.path(), version));
    assert_eq!(jdk::for_maven("3.6.3", &jdks, None).unwrap(), jdks[1].path);
    assert_eq!(
        jdk::for_maven("3.9.9", &jdks[..1], None).unwrap(),
        jdks[0].path
    );
    assert_eq!(
        jdk::for_maven("4.0.0-rc-5", &jdks[..1], None).unwrap_err(),
        "The project uses Maven 4.0.0-rc-5, which runs on Java 17 or later, and no JDK of Java 17 \
         or later was found on this machine."
    );
}

#[test]
fn maven_looks_in_the_users_repository_by_a_url_it_can_read() {
    let settings = maven::settings(Some(Path::new("/home/an é & 100%/.m2/repository")));
    assert!(
        settings.contains("<url>file:///home/an%20é%20%26%20100%25/.m2/repository</url>"),
        "{settings}"
    );
    assert!(!maven::settings(None).contains("<profile>"));
}

#[test]
fn maven_never_downloads_over_plain_http() {
    for user in [None, Some(Path::new("/home/a/.m2/repository"))] {
        let settings = maven::settings(user);
        assert!(
            settings.contains("<mirrorOf>external:http:*</mirrorOf>")
                && settings.contains("<blocked>true</blocked>"),
            "{settings}"
        );
    }
}

#[test]
fn no_build_runs_while_it_could_read_a_password_beside_an_installed_maven() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().join("maven");
    fake_maven(&home, "3.9.9");
    let places = Places {
        maven_homes: vec![home.clone()],
        ..Places::default()
    };
    let settings = home.join("conf/settings.xml");
    let refused = |text: &str, reads: bool| {
        fs::write(&settings, text).unwrap();
        maven::exposed(&maven::installed_settings(&places), |_| reads)
    };
    let secret = "<settings><servers><server><password>a</password></server></servers></settings>";
    let why = refused(secret, true).unwrap();
    assert!(why.contains("settings.xml"), "{why}");
    assert_eq!(refused(secret, false), None);
    // As Maven's own show how to give one.
    let own = "<settings><!-- <server><password>a</password></server> --><servers/></settings>";
    assert_eq!(refused(own, true), None);
    assert!(refused("<!-- a --><passphrase>b</passphrase><!-- c -->", true).is_some());
    assert!(refused("<!-- <password>a</password>", true).is_some());
    // The other file it can have.
    fs::rename(&settings, home.join("conf/toolchains.xml")).unwrap();
    assert!(maven::exposed(&maven::installed_settings(&places), |_| true).is_some());
}

#[test]
fn builds_read_the_users_repository_unless_it_is_turned_off() {
    let folder = tempfile::tempdir().unwrap();
    let repository = folder.path().join("home/.m2/repository");
    fs::create_dir_all(&repository).unwrap();
    let places = Places {
        home: Some(folder.path().join("home")),
        ..Places::default()
    };
    let mut builds = builds(folder.path(), folder.path(), places, Arc::new(every_file));
    let read = builds.user_repository().expect("it's found");
    assert_eq!(
        read.canonicalize().unwrap(),
        repository.canonicalize().unwrap()
    );
    builds.reads_repository = false;
    assert_eq!(builds.user_repository(), None);
}

/// A folder that looks like a Maven of `version`.
fn fake_maven(home: &Path, version: &str) {
    for (file, text) in [
        ("bin/m2.conf", "main"),
        ("boot/plexus-classworlds-2.8.0.jar", "boot"),
        ("conf/settings.xml", "<password>secret</password>"),
        ("conf/logging/simplelogger.properties", "log"),
    ] {
        let at = home.join(file);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    }
    fs::create_dir_all(home.join("lib")).unwrap();
    fs::write(home.join(format!("lib/maven-core-{version}.jar")), "core").unwrap();
}

/// A zip of the folder at `folder`, as Maven's own are.
fn zip(folder: &Path) -> Vec<u8> {
    use std::io::Write as _;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for file in every_file(folder).unwrap() {
        let name = file.to_str().unwrap().replace('\\', "/");
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&fs::read(folder.join(file)).unwrap())
            .unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Has one file, at one URL, and counts how often it's asked for one.
#[derive(Debug, Default)]
struct OneFile {
    url: String,
    bytes: Vec<u8>,
    asked: AtomicUsize,
}

impl Fetch for OneFile {
    fn fetch(
        &self,
        url: &str,
        _: u64,
        _: &dyn Fn() -> bool,
    ) -> std::result::Result<Vec<u8>, DownloadError> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if url == self.url {
            Ok(self.bytes.clone())
        } else {
            Err(DownloadError::NotFound)
        }
    }
}

#[test]
fn an_installed_maven_is_copied_without_its_settings() {
    let folder = tempfile::tempdir().unwrap();
    let (worktree, installed) = (folder.path().join("a"), folder.path().join("installed"));
    fs::create_dir(&worktree).unwrap();
    fake_maven(&installed, "3.6.3");
    let places = Places {
        maven_homes: vec![installed.clone()],
        ..Places::default()
    };
    let builds = builds(&worktree, folder.path(), places, Arc::new(every_file));
    let copy = builds.find_maven(&|| false).unwrap().unwrap();
    assert!(copy.starts_with(&builds.folders.mavens), "{copy:?}");
    assert_eq!(maven::version(&copy).unwrap(), "3.6.3");
    assert!(copy.join("conf/logging/simplelogger.properties").is_file());
    assert!(!copy.join("conf/settings.xml").exists());
}

#[test]
fn the_maven_a_wrapper_names_is_downloaded_once_unless_it_is_installed() {
    let folder = tempfile::tempdir().unwrap();
    let (worktree, packed) = (folder.path().join("a"), folder.path().join("packed"));
    fake_maven(&packed.join("apache-maven-3.9.9"), "3.9.9");
    let fetch = Arc::new(OneFile {
        url: "https://repo.example/apache-maven-3.9.9-bin.zip".into(),
        bytes: zip(&packed),
        asked: AtomicUsize::new(0),
    });
    let wrapper = worktree.join(".mvn/wrapper/maven-wrapper.properties");
    fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
    let find = |places: Places, text: &str| {
        fs::write(&wrapper, text).unwrap();
        let mut builds = builds(&worktree, folder.path(), places, Arc::new(every_file));
        builds.downloads = Downloads::new(true, fetch.clone());
        builds.find_maven(&|| false).unwrap()
    };
    let asked = || fetch.asked.load(Ordering::Relaxed);
    let url = format!("distributionUrl={}\n", fetch.url);

    // One that isn't what the project says it is isn't used.
    let wrong = find(
        Places::default(),
        &format!("{url}distributionSha256Sum=00\n"),
    );
    assert!(wrong.unwrap_err().contains("doesn't have the hash"));
    let sum = install::hash(&fetch.bytes);
    let right = format!("{url}distributionSha256Sum={sum}\n");
    let home = find(Places::default(), &right).unwrap();
    assert_eq!(maven::version(&home).unwrap(), "3.9.9");
    assert_eq!(asked(), 2);
    assert_eq!(find(Places::default(), &right).unwrap(), home);
    assert_eq!(asked(), 2);
    // One downloaded for a branch that gives no hash isn't taken for one that has it.
    find(Places::default(), &url).unwrap();
    let wrong = find(
        Places::default(),
        &format!("{url}distributionSha256Sum=00\n"),
    );
    assert!(wrong.unwrap_err().contains("doesn't have the hash"));
    assert_eq!(asked(), 4);

    // One installed here is used when it's the same version, and only then.
    let installed = |version: &str| {
        let home = folder.path().join(version);
        fake_maven(&home, version);
        Places {
            maven_homes: vec![home],
            ..Places::default()
        }
    };
    let elsewhere = "distributionUrl=https://repo.example/other/apache-maven-3.8.1-bin.zip\n";
    let home = find(installed("3.8.1"), elsewhere).unwrap();
    assert_eq!(maven::version(&home).unwrap(), "3.8.1");
    assert_eq!(asked(), 4);
    let missing = find(installed("3.6.3"), elsewhere).unwrap_err();
    assert_eq!(
        missing,
        "The project uses Maven 3.8.1, from \
         https://repo.example/other/apache-maven-3.8.1-bin.zip, which Tarkka couldn't download: \
         nothing is there, or it needs a password."
    );
    let inside = "distributionUrl=http://nexus.internal/apache-maven-3.8.1-bin.zip\n";
    let refused = find(Places::default(), inside).unwrap_err();
    assert!(refused.contains("only from HTTPS"), "{refused}");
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

/// Makes a link to a file, or says it can't, as only some may on Windows.
fn link_file(target: &str, link: &Path) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link).is_ok();
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link).is_ok();
}

#[test]
fn a_link_is_copied_only_as_another_file_git_lists() {
    let mut copying = Copying::new(&["docs/real.txt", "a/b/c.txt"]);
    let worktree = copying.mirror.worktree.clone();
    fs::write(worktree.join(".env"), "secret").unwrap();
    fs::create_dir(worktree.join(".git")).unwrap();
    fs::write(worktree.join(".git/config"), "secret").unwrap();
    fs::write(worktree.parent().unwrap().join("outside.txt"), "secret").unwrap();
    let absolute = worktree.join("docs/real.txt");
    let links = [
        ("same.txt", "docs/real.txt", true),
        ("a/up.txt", "../docs/./real.txt", true),
        ("again.txt", "same.txt", true),
        ("env.txt", ".env", false),
        ("git.txt", ".git/config", false),
        ("a/env.txt", "../docs/../.env", false),
        ("hop.txt", "env.txt", false),
        ("out.txt", "../outside.txt", false),
        ("round.txt", "round.txt", false),
        ("absolute.txt", absolute.to_str().unwrap(), false),
    ];
    for (link, target, _) in links {
        if !link_file(target, &worktree.join(link)) {
            // Windows lets only some make one. CI's machines are let.
            return;
        }
        copying.mirror.files.push(link.into());
    }
    copying.copy();
    for (link, _, copied) in links {
        let expected = copied.then(|| "docs/real.txt first".to_owned());
        assert_eq!(copying.read(link), expected, "{link}");
    }
    // One that led to a file Git lists, and now to one it doesn't, isn't left there.
    fs::remove_file(worktree.join("same.txt")).unwrap();
    assert!(link_file(".env", &worktree.join("same.txt")));
    copying.copy();
    assert_eq!(copying.read("same.txt"), None);
}

#[test]
fn a_file_in_a_folder_that_became_a_link_is_not_copied() {
    let copying = Copying::new(&["src/A.java", "B.java"]);
    copying.copy();
    let worktree = &copying.mirror.worktree;
    fs::rename(worktree.join("src"), worktree.join("ignored")).unwrap();
    sandbox::link_folder(&worktree.join("src"), &worktree.join("ignored")).unwrap();
    copying.copy();
    assert_eq!(copying.read("src/A.java"), None);
    assert_eq!(copying.read("B.java").unwrap(), "B.java first");
}

#[test]
fn a_file_renamed_only_in_case_is_copied() {
    let mut copying = Copying::new(&["src/Foo.java"]);
    copying.copy();
    let worktree = copying.mirror.worktree.clone();
    fs::rename(worktree.join("src/Foo.java"), worktree.join("src/foo.java")).unwrap();
    copying.mirror.files = vec!["src/foo.java".into()];
    copying.copy();
    let names: Vec<_> = (fs::read_dir(copying.project().join("src")).unwrap())
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["foo.java"]);
}

#[test]
fn a_link_a_build_left_in_a_files_place_is_replaced() {
    let copying = Copying::new(&["src/A.java"]);
    copying.copy();
    let (at, other) = (copying.project().join("src/A.java"), copying.project());
    fs::remove_file(&at).unwrap();
    sandbox::link_folder(&at, &other).unwrap();
    copying.copy();
    assert_eq!(copying.read("src/A.java").unwrap(), "src/A.java first");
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

/// The builds of `worktree`, with their folders in `cache`, copied by this test executable.
fn builds(worktree: &Path, cache: &Path, places: Places, files: ListFiles) -> WorktreeBuilds {
    let tools = Tools {
        plugin: "test".into(),
        host: crate::fixtures::host_command("fixtures::plugin_host"),
        places,
        sandboxed: true,
        sandbox_state: cache.join("sandbox"),
        files,
        reads_repository: true,
        fetch: Arc::new(crate::Https::default()),
    };
    WorktreeBuilds::new(worktree, &cache.join("builds"), tools).unwrap()
}

/// Has Maven resolve the libraries of a project of its own, in a folder inside `files`, with the
/// Maven the worktree `TARKKA_MAVEN_PROJECT` names uses. It downloads Maven, its plugins and the
/// library the first time, so only when asked. It keeps them in `TARKKA_MAVEN_CACHE`.
#[test]
#[ignore = "downloads Maven's plugins, and needs a project and a JDK"]
fn maven_resolves_libraries_in_the_sandbox() {
    let named = |key: &str| PathBuf::from(std::env::var_os(key).expect(key));
    let (project, cache) = (named("TARKKA_MAVEN_PROJECT"), named("TARKKA_MAVEN_CACHE"));
    let builds = builds(&project, &cache, Places::from_env(), Arc::new(every_file));
    let pom = |version: &str| BuildFile {
        name: "probe/1-main/pom.xml".into(),
        contents: format!(
            "<project><modelVersion>4.0.0</modelVersion><groupId>probe</groupId>\
             <artifactId>main</artifactId><version>1</version><dependencies><dependency>\
             <groupId>com.google.code.gson</groupId><artifactId>gson</artifactId>\
             <version>{version}</version></dependency></dependencies></project>"
        )
        .into_bytes(),
    };
    // The JDK it's to run on, as it's lent, if not one Tarkka chooses.
    let jdk = std::env::var("TARKKA_BUILD_JDK").ok();
    let run = |version: &str| {
        let call = host::RunMaven {
            files: vec![pom(version)],
            args: [
                "-q",
                "-f",
                "{build}/files/probe/1-main/pom.xml",
                "org.apache.maven.plugins:maven-dependency-plugin:3.8.1:build-classpath",
                "-Dmdep.outputFile={build}/out/classpath.txt",
                "org.apache.maven.plugins:maven-help-plugin:3.5.1:evaluate",
                "-Dexpression=java.home",
                "-Doutput={build}/out/home.txt",
            ]
            .map(Into::into)
            .into(),
            jdk: jdk.clone(),
        };
        builds.run(BuildCall::Maven(call), &|| false)
    };
    run("2.11.0").unwrap();
    let classpath = fs::read_to_string(builds.folders.build.join("out/classpath.txt")).unwrap();
    let repository = builds.folders.maven.join("repository");
    assert!(
        std::env::split_paths(classpath.trim())
            .any(|jar| jar.starts_with(&repository) && jar.ends_with("gson-2.11.0.jar")),
        "{classpath}"
    );
    let home = fs::read_to_string(builds.folders.build.join("out/home.txt")).unwrap();
    assert!(
        (jdk.as_ref()).is_none_or(|jdk| Path::new(home.trim()).ends_with(jdk)),
        "{home}"
    );
    let Err(BuildError::Failed(why)) = run("0.0.0-none") else {
        panic!("it found one");
    };
    assert!(why.contains("gson:jar:0.0.0-none"), "{why}");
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
    let builds = builds(
        &worktree,
        folder.path(),
        Places::default(),
        Arc::new(every_file),
    );
    // As an earlier build could have left, to have Tarkka write outside its folder.
    let project = builds.folders.build.join("project");
    fs::create_dir(&project).unwrap();
    sandbox::link_folder(&project.join("src"), &outside).unwrap();
    let copied = builds.copy(
        vec![BuildFile {
            name: "probe/model.gradle".into(),
            contents: b"script".to_vec(),
        }],
        Vec::new(),
        &|| false,
    );
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0, "{copied:?}");
    // Without the link, it's copied. On Windows, copying already replaced the link.
    fs::remove_file(project.join("src")).ok();
    builds.copy(Vec::new(), Vec::new(), &|| false).unwrap();
    assert_eq!(
        fs::read_to_string(project.join("src/A.java")).unwrap(),
        "class A {}"
    );
    let bad = builds.copy(
        vec![BuildFile {
            name: "../model.gradle".into(),
            contents: Vec::new(),
        }],
        Vec::new(),
        &|| false,
    );
    assert!(bad.unwrap_err().to_string().contains("isn't a plain one"));
}

#[test]
fn the_copy_stops_with_its_server() {
    let folder = tempfile::tempdir().unwrap();
    let cache = folder.path();
    let builds = builds(cache, cache, Places::default(), Arc::new(every_file));
    let mut builds = builds;
    // Its host never says it's one.
    builds.host = crate::fixtures::host_command("fixtures::silent_host");
    let started = Instant::now();
    let asked = AtomicUsize::new(0);
    let stopped = builds.copy(Vec::new(), Vec::new(), &|| {
        asked.fetch_add(1, Ordering::Relaxed) > 1
    });
    assert!(format!("{:#}", stopped.unwrap_err()).ends_with(STOPPED));
    assert!(started.elapsed() < Duration::from_secs(30));
}

/// On Windows, programs in sandboxes of one name can take each other over.
#[test]
fn builds_share_no_sandbox_with_the_copy_or_another_repositorys() {
    let folder = tempfile::tempdir().unwrap();
    let of = |name: &str| {
        let worktree = folder.path().join(name);
        fs::create_dir_all(&worktree).unwrap();
        let builds = builds(
            &worktree,
            folder.path(),
            Places::default(),
            Arc::new(every_file),
        );
        (builds.copy_sandbox, builds.build_sandbox)
    };
    let (first, second) = (of("first"), of("second"));
    assert_ne!(first.1, second.1);
    assert_ne!(first.0, first.1);
}

#[test]
fn one_build_of_a_worktree_runs_at_a_time() {
    let folder = tempfile::tempdir().unwrap();
    let new = || {
        builds(
            folder.path(),
            folder.path(),
            Places::default(),
            Arc::new(every_file),
        )
    };
    let (first, second) = (new(), new());
    let build = &first.folders.build;
    let held = first.lock(build, &|| false).unwrap();
    let asked = AtomicBool::new(false);
    // It waits, until its server stops.
    let waited = second.lock(build, &|| asked.swap(true, Ordering::Relaxed));
    assert_eq!(waited.unwrap_err().to_string(), STOPPED);
    drop(held);
    once_let_go(|| second.lock(build, &|| true).is_ok());
}

#[test]
fn a_build_runs_on_the_jdk_the_user_chose_if_its_tool_does() {
    let folder = tempfile::tempdir().unwrap();
    let jdks = ["1.8.0_402", "11.0.2", "21.0.8", "27"].map(|version| jdk(folder.path(), version));
    let gradle =
        |uses_gradle: &str, wanted: &str| jdk::for_gradle(&uses(uses_gradle), &jdks, Some(wanted));
    assert_eq!(gradle("8.12", "11.0.2").unwrap(), jdks[1].path);
    assert_eq!(
        gradle("8.12", "27").unwrap_err(),
        "The project uses Gradle 8.12, which Tarkka runs on Java 11 to 23, and 27 is Java 27."
    );
    // Newer than any Tarkka knows, which may run on newer JDKs than it knows too.
    assert_eq!(gradle("10.0", "27").unwrap(), jdks[3].path);
    let maven = |wanted: &str| jdk::for_maven("3.9.9", &jdks, Some(wanted));
    assert_eq!(maven("27").unwrap(), jdks[3].path);
    assert_eq!(
        maven("1.8.0_402").unwrap_err(),
        "The project uses Maven 3.9.9, which Tarkka runs on Java 11 or later, and 1.8.0_402 is \
         Java 8."
    );
    assert_eq!(
        maven("24").unwrap_err(),
        "The JDK 24 isn't on this machine any more."
    );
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
    let builds = builds(&worktree, folder.path(), places, Arc::new(every_file));
    builds.copy(Vec::new(), Vec::new(), &|| false).unwrap();
    for jdk in &jdks {
        // The command the wrapper is run with, with the probe in its place.
        let mut command = builds.gradle_command(jdk, std::slice::from_ref(jdk), &[]);
        command.set_args([builds.folders.build.join("project/Probe.java")]);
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

/// Runs a stand-in for Maven, as for a pull request and as in a worktree of the user's, on the
/// first JDK on this machine a sandbox can read, so on a machine without one it checks nothing.
#[test]
fn maven_is_started_as_its_own_script_would() {
    let folder = tempfile::tempdir().unwrap();
    let (worktree, home) = (folder.path().join("worktree"), folder.path().join("maven"));
    fs::create_dir_all(worktree.join(".mvn")).unwrap();
    fs::write(worktree.join(".mvn/jvm.config"), "-Dfrom.jvm.config=yes\n").unwrap();
    let places = Places {
        maven_homes: vec![home.clone()],
        ..Places::from_env()
    };
    let jdks = places.find(FolderKind::Jdks);
    let mut builds = builds(&worktree, folder.path(), places, Arc::new(every_file));
    builds.copy(Vec::new(), Vec::new(), &|| false).unwrap();
    let compiler = |jdk: &Path| {
        let name = if cfg!(windows) { "javac.exe" } else { "javac" };
        jdk.join("bin").join(name)
    };
    let jdk = jdks.into_iter().find(|Found { path, .. }| {
        let runs = jdk::java_version(path).is_some_and(|version| version >= jdk::OLDEST);
        if !runs || !compiler(path).is_file() {
            return false;
        }
        let command = builds.gradle_command(path, std::slice::from_ref(path), &[]);
        !command.spawn().unwrap().unreadable().contains(path)
    });
    let Some(jdk) = jdk else { return };

    let classes = folder.path().join("classes");
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/java-agent/test/Launcher.java");
    let compiled = std::process::Command::new(compiler(&jdk.path))
        .arg("-d")
        .args([classes.as_os_str(), source.as_ref()])
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    fake_maven(&home, "3.9.9");
    let jar = home.join("boot/plexus-classworlds-2.8.0.jar");
    fs::write(jar, zip(&classes)).unwrap();

    let outside = folder.path().join("outside.txt");
    fs::write(&outside, "the user's own").unwrap();
    for sandboxed in [true, false] {
        builds.sandboxed = sandboxed;
        let run = |last: &str| {
            let call = host::RunMaven {
                files: Vec::new(),
                args: vec![
                    "-q".into(),
                    format!("-Doutside={}", outside.display()),
                    last.into(),
                ],
                jdk: jdk.name.clone(),
            };
            builds.run(BuildCall::Maven(call), &|| false)
        };
        run("{build}/out/told.txt").unwrap();
        let build = &builds.folders.build;
        let told = fs::read_to_string(build.join("out/told.txt")).unwrap();
        let told: Vec<_> = told.lines().collect();
        let copy = builds.find_maven(&|| false).unwrap().unwrap();
        let shared = &builds.folders.maven;
        for expected in [
            "--batch-mode".to_owned(),
            format!("-Dmaven.repo.local={}", shared.join("repository").display()),
            "-q".into(),
            format!("maven.home={}", copy.display()),
            format!(
                "classworlds.conf={}",
                copy.join("bin").join("m2.conf").display()
            ),
            "from.jvm.config=yes".into(),
            "in project".into(),
            maven::settings(builds.user_repository().as_deref()),
            format!("reads outside: {}", !sandboxed),
        ] {
            assert!(told.contains(&expected.as_str()), "{expected}: {told:#?}");
        }
        // A home of its own in the sandbox, and the user's, with their settings, out of it.
        let own_home = format!("user.home={}", shared.join("user").display());
        assert_eq!(told.contains(&own_home.as_str()), sandboxed, "{told:#?}");
        assert_eq!(
            run("fail"),
            Err(BuildError::Failed("It failed as it was told to".into()))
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
    let builds = builds(&project, &cache, Places::from_env(), Arc::new(every_file));
    // The JDK it's to run on, as it's lent, if not one Tarkka chooses.
    let jdk = std::env::var("TARKKA_BUILD_JDK").ok();
    let script = "gradle.projectsLoaded { \
                  new File(System.getProperty('told')).text = System.getProperty('java.home') }";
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
        jdk: jdk.clone(),
    };
    builds.run(BuildCall::Gradle(call), &|| false).unwrap();
    let told = builds.folders.build.join("out/told.txt");
    let home = fs::read_to_string(told).unwrap();
    assert!(
        jdk.is_none_or(|jdk| Path::new(&home).ends_with(jdk)),
        "{home}"
    );
}
