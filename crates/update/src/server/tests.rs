use std::{
    io::{BufRead as _, BufReader, Write as _},
    net::TcpListener,
    thread,
};

use super::*;

const LIST: &str = include_str!("../signed/ssh_keygen/releases.json");
const KEY: &str = include_str!("../signed/ssh_keygen/key.pub");

/// What a check finds on a server that answers with `list`, and the first line of its request.
fn check(list: &'static str) -> (Result<VelopackAssetFeed, Error>, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let answer = thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        let mut request = BufReader::new(&connection).lines().map(Result::unwrap);
        let first = request.next().unwrap();
        request.find(String::is_empty).unwrap();
        let length = list.len();
        write!(
            connection,
            "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{list}"
        )
        .unwrap();
        first
    });
    let feed = Server::new(&url, KEY).get_release_feed("test", &Manifest::default(), "");
    (feed, answer.join().unwrap())
}

#[test]
fn it_asks_for_one_list_and_checks_who_signed_it() {
    let (feed, request) = check(LIST);
    assert_eq!(request, "GET /releases.json HTTP/1.1");
    let releases = newer_than(&Version::new(0, 1, 0), feed.unwrap());
    let versions: Vec<_> = releases.iter().map(|release| &release.version).collect();
    assert_eq!(versions, ["0.2.0"]);

    let unsigned = r#"{"releases": "{\"channels\": {}}", "signature": ""}"#;
    let error = check(unsigned).0.unwrap_err().to_string();
    assert!(
        error.starts_with("The release list isn't signed"),
        "{error}"
    );
}
