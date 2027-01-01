use super::*;

/// Makes a JDK in `path`: its `release` file, and `java` in its `bin`.
fn make_jdk(path: &Path) {
    fs::create_dir_all(path.join("bin")).unwrap();
    fs::write(path.join("release"), "JAVA_VERSION=\"21\"").unwrap();
    fs::write(path.join("bin").join(JAVA), "").unwrap();
}

fn in_home(home: &Path) -> Places {
    Places {
        home: Some(home.to_path_buf()),
        ..Places::default()
    }
}

fn named(found: &[Found]) -> Vec<(&str, &Path)> {
    (found.iter())
        .map(|found| (found.name.as_deref().unwrap(), found.path.as_path()))
        .collect()
}

#[test]
fn every_jdk_is_found_once_each_under_a_name_of_its_own() {
    let home = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let jdks = home.path().join(".jdks");
    make_jdk(&jdks.join("jdk-21"));
    make_jdk(&jdks.join("jdk-25"));
    // A folder without `java` isn't one.
    fs::create_dir_all(jdks.join("notes")).unwrap();
    // A macOS bundle, named by its bundle.
    let bundle = home
        .path()
        .join("Library/Java/JavaVirtualMachines/temurin-17.jdk");
    make_jdk(&bundle.join("Contents/Home"));
    // Another JDK called jdk-21.
    make_jdk(&elsewhere.path().join("jdk-21"));
    let places = Places {
        // The same JDK as one in `.jdks`, which is found once.
        java_home: Some(jdks.join("jdk-25")),
        jdk_folders: vec![elsewhere.path().to_path_buf()],
        ..in_home(home.path())
    };
    let found = places.find(FolderKind::Jdks);
    assert_eq!(
        named(&found),
        [
            ("jdk-25", jdks.join("jdk-25").as_path()),
            ("jdk-21", jdks.join("jdk-21").as_path()),
            ("temurin-17.jdk", bundle.join("Contents/Home").as_path()),
            ("jdk-21-2", elsewhere.path().join("jdk-21").as_path()),
        ]
    );
}

#[test]
fn the_jdk_of_the_java_on_path_is_found() {
    let home = tempfile::tempdir().unwrap();
    let jdk = home.path().join("tools/jdk-21");
    make_jdk(&jdk);
    let places = Places {
        path: vec![home.path().join("nothing"), jdk.join("bin")],
        ..in_home(home.path())
    };
    let [found] = places.find(FolderKind::Jdks).try_into().unwrap();
    assert_eq!(found.name.as_deref(), Some("jdk-21"));
    assert_eq!(
        found.path.canonicalize().unwrap(),
        jdk.canonicalize().unwrap()
    );
}

#[test]
fn a_repository_is_found_only_when_it_is_there() {
    let home = tempfile::tempdir().unwrap();
    let places = in_home(home.path());
    assert_eq!(places.find(FolderKind::MavenRepository), []);
    assert_eq!(places.find(FolderKind::GradleCaches), []);
    let maven = home.path().join(".m2/repository");
    let gradle = home.path().join(".gradle/caches/modules-2");
    fs::create_dir_all(&maven).unwrap();
    fs::create_dir_all(&gradle).unwrap();
    let only = |path: &Path| {
        vec![Found {
            name: None,
            path: path.to_path_buf(),
        }]
    };
    assert_eq!(places.find(FolderKind::MavenRepository), only(&maven));
    assert_eq!(places.find(FolderKind::GradleCaches), only(&gradle));
    // Gradle's home can be elsewhere.
    let elsewhere = tempfile::tempdir().unwrap();
    let moved = elsewhere.path().join("caches/modules-2");
    fs::create_dir_all(&moved).unwrap();
    let places = Places {
        gradle_home: Some(elsewhere.path().to_path_buf()),
        ..places
    };
    assert_eq!(places.find(FolderKind::GradleCaches), only(&moved));
}

#[test]
fn the_home_and_folders_of_credentials_are_never_lent() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    for folder in [
        ".ssh/keys",
        ".aws",
        ".config/gcloud/x",
        ".m2/repository",
        ".config/other",
    ] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    let refused = |path: &Path| refused(path, Some(home));
    assert!(refused(home));
    assert!(refused(home.parent().unwrap()));
    assert!(refused(&home.join(".ssh")));
    assert!(refused(&home.join(".ssh/keys")));
    assert!(refused(&home.join(".aws")));
    assert!(refused(&home.join(".config/gcloud/x")));
    assert!(!refused(&home.join(".m2/repository")));
    assert!(!refused(&home.join(".config/other")));
    // Nor a folder that holds one, or the settings beside Maven's repository.
    fs::create_dir_all(home.join(".gradle/caches/modules-2")).unwrap();
    assert!(refused(&home.join(".config")));
    assert!(refused(&home.join(".m2")));
    assert!(refused(&home.join(".gradle")));
    assert!(!refused(&home.join(".gradle/caches/modules-2")));
    // A dotfiles repository can hold the folder itself.
    let kept = home.join("dotfiles/kube");
    fs::create_dir_all(&kept).unwrap();
    sandbox::link_folder(&home.join(".kube"), &kept).unwrap();
    assert!(refused(&home.join(".kube")));
    assert!(refused(&kept));
    assert!(refused(&home.join("dotfiles")));
    // Even when it's where a JDK is said to be.
    let ssh = home.join(".ssh/jdk");
    make_jdk(&ssh);
    let places = Places {
        java_home: Some(ssh),
        ..in_home(home)
    };
    assert_eq!(places.find(FolderKind::Jdks), []);
}
