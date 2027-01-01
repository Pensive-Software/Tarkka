use std::{
    io::Write as _,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use super::*;

fn fixture() -> (tempfile::TempDir, Installs, Release, Vec<u8>) {
    let directory = tempfile::tempdir().unwrap();
    let installs = Installs::new(directory.path().join("cache"));
    let mut encoder = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    encoder.write_all(b"fixture executable").unwrap();
    let bytes = encoder.finish().unwrap();
    let release = Release {
        server: "rust-analyzer".into(),
        target: "test-target".into(),
        version: "test-version".into(),
        url: "https://example.invalid/server.gz".into(),
        checksum: format!("sha256:{:x}", Sha256::digest(&bytes)),
        archive: "gz".into(),
        executable: "rust-analyzer".into(),
    };
    (directory, installs, release, bytes)
}

#[test]
fn pinned_releases_cover_every_desktop_and_use_checked_https_archives() {
    for target in [
        "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-msvc",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
    ] {
        for kind in ServerKind::ALL {
            let release = Release::for_target(kind, target).unwrap();
            assert!(release.url.starts_with(match kind {
                ServerKind::RustAnalyzer =>
                    "https://github.com/rust-lang/rust-analyzer/releases/download/",
                ServerKind::TsGo => "https://registry.npmjs.org/@typescript/native-preview-",
            }));
            let (algorithm, hash) = release.checksum.split_once(':').unwrap();
            assert_eq!(hash.len(), if algorithm == "sha256" { 64 } else { 128 });
            assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert!(
                release
                    .executable
                    .split('/')
                    .all(|part| !part.is_empty() && part != "..")
            );
        }
    }
}

#[test]
fn an_install_is_published_whole_and_reused_offline() {
    let (_directory, installs, release, bytes) = fixture();
    let command = installs
        .install(ServerKind::RustAnalyzer, &release, |_, path| {
            Ok(fs::write(path, &bytes)?)
        })
        .unwrap();
    assert_eq!(fs::read(&command.program).unwrap(), b"fixture executable");
    let cached = installs
        .install(ServerKind::RustAnalyzer, &release, |_, _| {
            panic!("a cached install needs no download")
        })
        .unwrap();
    assert_eq!(cached.program, command.program);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(command.program).unwrap().permissions().mode();
        assert_ne!(mode & 0o111, 0);
    }
}

#[test]
fn a_bad_checksum_leaves_nothing_behind() {
    let (_directory, installs, release, _) = fixture();
    let error = installs
        .install(ServerKind::RustAnalyzer, &release, |_, path| {
            Ok(fs::write(path, b"corrupted download")?)
        })
        .unwrap_err();
    assert!(error.to_string().contains("checksum"), "{error}");
    let parent = installs
        .directory
        .join(&release.server)
        .join(&release.version);
    assert!(!parent.join(&release.target).exists());
    assert!(fs::read_dir(parent).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".install-")
    }));
}

#[test]
fn two_installs_at_once_share_one_download() {
    let (_directory, installs, release, bytes) = fixture();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let downloads = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..2)
        .map(|_| {
            let installs = Installs::new(installs.directory.clone());
            let (release, bytes) = (release.clone(), bytes.clone());
            let (barrier, downloads) = (barrier.clone(), downloads.clone());
            std::thread::spawn(move || {
                barrier.wait();
                installs
                    .install(ServerKind::RustAnalyzer, &release, |_, path| {
                        downloads.fetch_add(1, Ordering::Relaxed);
                        std::thread::sleep(Duration::from_millis(50));
                        Ok(fs::write(path, bytes)?)
                    })
                    .unwrap()
                    .program
            })
        })
        .collect();
    let paths: Vec<_> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    assert_eq!(paths[0], paths[1]);
    assert_eq!(downloads.load(Ordering::Relaxed), 1);
}

fn npm_archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let encoder = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    let mut archive = tar::Builder::new(encoder);
    for (path, bytes) in files {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(bytes.len() as u64);
        header.set_cksum();
        archive.append_data(&mut header, path, *bytes).unwrap();
    }
    archive.into_inner().unwrap().finish().unwrap()
}

#[test]
fn tsgos_package_keeps_its_standard_library() {
    let (_directory, installs, mut release, _) = fixture();
    release.server = "tsgo".into();
    release.executable = "lib/tsgo".into();
    release.archive = "tgz".into();
    let bytes = npm_archive(&[
        ("package/lib/tsgo", b"native binary"),
        ("package/lib/lib.d.ts", b"standard library"),
        ("package/LICENSE", b"license"),
    ]);
    release.checksum = format!("sha512:{:x}", Sha512::digest(&bytes));
    let command = installs
        .install(ServerKind::TsGo, &release, |_, path| {
            Ok(fs::write(path, &bytes)?)
        })
        .unwrap();
    let lib = command.program.parent().unwrap();
    assert_eq!(fs::read(lib.join("lib.d.ts")).unwrap(), b"standard library");
    assert_eq!(
        fs::read(lib.parent().unwrap().join("LICENSE")).unwrap(),
        b"license"
    );
    assert_eq!(command.args, ["--lsp", "--stdio"]);
}

#[test]
fn a_zip_gives_up_only_the_named_executable() {
    let (directory, _installs, mut release, _) = fixture();
    release.archive = "zip".into();
    release.executable = "rust-analyzer.exe".into();
    let path = directory.path().join("release.zip");
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("rust-analyzer.exe", options).unwrap();
    zip.write_all(b"windows executable").unwrap();
    zip.start_file("../outside", options).unwrap();
    zip.write_all(b"must not extract").unwrap();
    zip.finish().unwrap();
    let destination = directory.path().join("extracted");
    fs::create_dir(&destination).unwrap();
    extract(&release, &path, &destination).unwrap();
    assert_eq!(
        fs::read(destination.join("rust-analyzer.exe")).unwrap(),
        b"windows executable"
    );
    assert!(!directory.path().join("outside").exists());
}

#[test]
fn links_in_an_archive_and_oversized_files_are_refused() {
    let (directory, _installs, mut release, _) = fixture();
    release.archive = "tgz".into();
    let path = directory.path().join("links.tgz");
    let encoder =
        flate2::write::GzEncoder::new(File::create(&path).unwrap(), flate2::Compression::fast());
    let mut archive = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Symlink);
    header.set_size(0);
    header.set_mode(0o777);
    archive
        .append_link(&mut header, "package/link", "../../outside")
        .unwrap();
    archive.into_inner().unwrap().finish().unwrap();
    let destination = directory.path().join("extracted");
    fs::create_dir(&destination).unwrap();
    assert!(extract(&release, &path, &destination).is_err());
    assert!(copy_limited(&b"too large"[..], &mut vec![], 3).is_err());
}
