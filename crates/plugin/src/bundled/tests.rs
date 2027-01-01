use std::{
    io::{Read as _, Write as _},
    net::TcpListener,
    thread,
};

use zip::write::SimpleFileOptions;

use super::*;
use crate::tests::once_let_go;

/// A plugin's zip, and its pin.
fn sample(version: &str) -> (Vec<u8>, Pin) {
    sample_with_server(version, "sample-server")
}

fn sample_with_server(version: &str, server: &str) -> (Vec<u8>, Pin) {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("plugin.toml", SimpleFileOptions::default())
        .unwrap();
    write!(
        zip,
        r#"id = "sample"
name = "Sample"
version = "{version}"

[[language_server]]
id = "{server}"
name = "Sample"
module = "sample.wasm"
languages = ["sample"]
group = {{ id = "sample", name = "Sample" }}
"#
    )
    .unwrap();
    zip.start_file("sample.wasm", SimpleFileOptions::default())
        .unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), &bytes).unwrap();
    let pin = Pin {
        id: "sample".into(),
        name: "Sample".into(),
        version: version.into(),
        description: String::new(),
        sha256: install::sha256(file.path()).unwrap(),
        size: bytes.len() as u64,
    };
    (bytes, pin)
}

/// A server that answers one request with `body`. Joining gives the path it was asked for.
fn serve(body: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let answering = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 1024];
        while !request.windows(4).any(|end| end == b"\r\n\r\n") {
            let read = stream.read(&mut buffer).unwrap();
            request.extend_from_slice(&buffer[..read]);
        }
        let length = body.len();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n"
        )
        .unwrap();
        // The client stops reading one that's too long.
        stream.write_all(&body).ok();
        let request = String::from_utf8(request).unwrap();
        request.split(' ').nth(1).unwrap().to_owned()
    });
    (url, answering)
}

#[test]
fn the_plugins_that_come_with_tarkka_are_pinned_well() {
    pins().unwrap();
}

#[test]
fn a_pin_without_a_whole_hash_is_refused() {
    let json = |sha256: &str| {
        format!(
            r#"[{{"id":"a","name":"A","version":"1","description":"","sha256":"{sha256}","size":1}}]"#
        )
    };
    parse(&json(&"0a".repeat(32))).unwrap();
    parse(&json(&"0A".repeat(32))).unwrap_err();
    parse(&json("0a")).unwrap_err();
}

#[test]
fn a_new_pin_downloads_its_version_and_removes_the_one_before() {
    let cache = tempfile::tempdir().unwrap();
    let (first, old) = sample("1.0.0");
    let (url, answering) = serve(first);
    assert!(old.installed(cache.path()).unwrap().is_none());
    let plugin = old.install(cache.path(), &url).unwrap();
    assert!(plugin.bundled);
    // A copy in the plugins folder has the ID alone.
    assert_eq!(plugin.key(), "bundled.sample");
    let path = format!("/plugins/sample/{}.zip", old.sha256);
    assert_eq!(answering.join().unwrap(), path);
    // It's there now, so nothing's downloaded.
    old.install(cache.path(), "http://127.0.0.1:9").unwrap();
    prune(cache.path(), std::slice::from_ref(&old));
    drop(plugin);
    assert!(old.installed(cache.path()).unwrap().is_some());

    let (second, new) = sample("2.0.0");
    let (url, _answering) = serve(second);
    let plugin = new.install(cache.path(), &url).unwrap();
    assert_eq!(plugin.manifest.version, "2.0.0");
    once_let_go(|| {
        prune(cache.path(), std::slice::from_ref(&new));
        old.installed(cache.path()).unwrap().is_none()
    });
    assert!(new.installed(cache.path()).unwrap().is_some());
}

#[test]
fn one_that_lost_a_file_is_downloaded_again() {
    let cache = tempfile::tempdir().unwrap();
    let (bytes, pin) = sample("1.0.0");
    for lost in ["plugin.toml", "sample.wasm"] {
        let (url, _answering) = serve(bytes.clone());
        let plugin = pin.install(cache.path(), &url).unwrap();
        let file = plugin.folder.join(lost);
        drop(plugin);
        std::fs::remove_file(&file).unwrap();
        assert!(pin.installed(cache.path()).unwrap().is_none(), "{lost}");
        let (url, _answering) = serve(bytes.clone());
        pin.install(cache.path(), &url).unwrap();
        assert!(file.is_file(), "{lost}");
        std::fs::remove_file(&file).unwrap();
    }
}

#[test]
fn a_server_not_called_what_its_plugin_is_is_refused() {
    let cache = tempfile::tempdir().unwrap();
    let (bytes, pin) = sample_with_server("1.0.0", "sampler");
    let (url, _answering) = serve(bytes);
    let error = pin.install(cache.path(), &url).unwrap_err();
    assert!(error.to_string().contains("sampler"), "{error}");
}

#[test]
fn anything_but_what_was_pinned_is_refused() {
    let cache = tempfile::tempdir().unwrap();
    let (bytes, pin) = sample("1.0.0");
    let mut changed = bytes.clone();
    changed[40] ^= 1;
    let longer = [bytes.as_slice(), b"more"].concat();
    let shorter = bytes[..bytes.len() - 1].to_vec();
    for body in [changed, longer, shorter] {
        let (url, _answering) = serve(body);
        assert!(pin.install(cache.path(), &url).is_err());
        assert!(pin.installed(cache.path()).unwrap().is_none());
    }
}
