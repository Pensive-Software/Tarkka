use std::{
    fs,
    io::{BufRead as _, BufReader},
    net::TcpListener,
    thread,
};

use tempfile::TempDir;

use super::*;

const LIST: &str = include_str!("../signed/ssh_keygen/releases.json");
const KEY: &str = include_str!("../signed/ssh_keygen/key.pub");

/// What `ask` gets from a server that answers with `body`, and the lines of its request.
fn answered<T>(body: &'static str, ask: impl FnOnce(Server) -> T) -> (T, Vec<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap()).leak();
    let answer = thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        let lines = BufReader::new(&connection).lines().map(Result::unwrap);
        let request = lines.take_while(|line| !line.is_empty()).collect();
        // Without a length, as a server that hides how much it sends would.
        write!(
            connection,
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{body}"
        )
        .unwrap();
        request
    });
    let got = ask(Server { url, keys: KEY });
    (got, answer.join().unwrap())
}

#[test]
fn it_asks_for_one_list_and_checks_who_signed_it() {
    let running = Manifest {
        version: Version::new(0, 1, 0),
        ..Manifest::default()
    };
    let check = |server: Server| server.get_release_feed("test", &running, "");
    let (feed, request) = answered(LIST, check);
    assert_eq!(request[0], "GET /releases.json HTTP/1.1");
    let agent = "user-agent: Tarkka/0.1.0";
    assert!(request.iter().any(|line| line == agent), "{request:?}");
    let releases = newer_than(&running.version, feed.unwrap());
    let versions: Vec<_> = releases.iter().map(|release| &release.version).collect();
    assert_eq!(versions, ["0.2.0"]);

    let unsigned = r#"{"releases": "{\"channels\": {}}", "signature": ""}"#;
    let error = answered(unsigned, check).0.unwrap_err().to_string();
    assert!(
        error.starts_with("The release list isn't signed"),
        "{error}"
    );
}

#[test]
fn it_saves_no_more_of_a_package_than_the_list_says_there_is() {
    let folder = TempDir::new().unwrap();
    let file = folder.path().join("package");
    let download = |size| {
        let package = VelopackAsset {
            FileName: "Tarkka-0.2.0-full.nupkg".into(),
            Size: size,
            ..VelopackAsset::default()
        };
        let (progress, percents) = mpsc::channel();
        let (saved, request) = answered("tarkka", |server| {
            server.download_release_entry(&package, &file, Some(progress))
        });
        assert_eq!(request[0], "GET /Tarkka-0.2.0-full.nupkg HTTP/1.1");
        saved.map(|()| percents.iter().last())
    };
    assert_eq!(download(6).unwrap(), Some(100));
    assert_eq!(fs::read_to_string(&file).unwrap(), "tarkka");

    download(5).unwrap_err();
    assert_eq!(fs::read_to_string(&file).unwrap(), "");
}
