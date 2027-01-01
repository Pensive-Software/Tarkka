use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

use super::*;

#[test]
fn plain_https_urls_are_fetched() {
    for url in [
        "https://repo1.maven.org/maven2/org/example/lib/1.0/lib-1.0.jar",
        "https://jitpack.io/com/github/someone/thing/v1.2/thing-v1.2.pom",
        "https://services.gradle.org/distributions/gradle-8.10-bin.zip",
        "https://repo.example:8443/a/b~c+d@e",
        "https://repo.example/",
        "https://Repo.Example/A",
    ] {
        assert!(is_plain(url), "{url}");
    }
}

#[test]
fn urls_that_are_not_plain_https_are_refused() {
    let long = format!("https://repo.example/{}", "a".repeat(MAX_URL));
    for url in [
        "http://repo.example/a",
        "HTTPS://repo.example/a",
        "file:///etc/passwd",
        "https://repo.example",
        "https:///a",
        "https://user@repo.example/a",
        "https://user:password@repo.example/a",
        "https://repo.example/a?b=c",
        "https://repo.example/a#b",
        "https://repo.example/a%2F..%2Fb",
        "https://repo.example/a/../b",
        "https://repo.example/./b",
        "https://repo.example//b",
        "https://repo.example/a\\b",
        "https://repo.example/a b",
        "https://repo.example/ä",
        "https://[::1]/a",
        "https://repo.example:0/a",
        "https://repo.example:65536/a",
        "https://repo.example:/a",
        "https://repo.example:+443/a",
        "https://-repo.example/a",
        "https://repo..example/a",
        "https://repo_example/a",
        long.as_str(),
    ] {
        assert!(!is_plain(url), "{url}");
    }
}

#[test]
fn addresses_on_the_internet_are_public() {
    for ip in [
        "8.8.8.8",
        "1.1.1.1",
        "151.101.0.1",
        "2606:4700::1111",
        "::ffff:8.8.8.8",
        "2002:808:808::1",
    ] {
        assert!(is_public(ip.parse().unwrap()), "{ip}");
    }
}

#[test]
fn addresses_on_this_machine_or_its_network_are_not_public() {
    for ip in [
        "127.0.0.1",
        "127.1.2.3",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "0.1.2.3",
        "192.0.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::127.0.0.1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::ffff:169.254.169.254",
        "2002:7f00:1::1",
        "2002:a9fe:a9fe::1",
        "64:ff9b::a00:1",
        "fc00::1",
        "fd12:3456::1",
        "fe80::1",
        "fec0::1",
        "ff02::1",
        "2001:db8::1",
        "3fff::1",
        // Teredo, a network's own NAT64 prefix, and the one that discards all it's sent.
        "2001:0:7f00:1::1",
        "64:ff9b:1::a00:1",
        "100::1",
    ] {
        assert!(!is_public(ip.parse().unwrap()), "{ip}");
    }
}

/// Answers each URL with its last part, after a while, counting how many it fetches at once.
#[derive(Debug, Default)]
struct Slow {
    going: Mutex<usize>,
    most: AtomicUsize,
    fetched: AtomicUsize,
    /// The limit each fetch was given.
    limits: Mutex<Vec<u64>>,
}

impl Fetch for Slow {
    fn fetch(&self, url: &str, limit: u64, _: &dyn Fn() -> bool) -> Result<Vec<u8>, DownloadError> {
        self.limits.lock().unwrap().push(limit);
        {
            let mut going = self.going.lock().unwrap();
            *going += 1;
            self.most.fetch_max(*going, Ordering::Relaxed);
        }
        thread::sleep(Duration::from_millis(20));
        *self.going.lock().unwrap() -= 1;
        self.fetched.fetch_add(1, Ordering::Relaxed);
        match url.rsplit('/').next().unwrap() {
            "missing" => Err(DownloadError::NotFound),
            name => Ok(name.as_bytes().to_vec()),
        }
    }
}

fn urls(names: impl IntoIterator<Item = impl std::fmt::Display>) -> Vec<String> {
    (names.into_iter())
        .map(|name| format!("https://repo.example/{name}"))
        .collect()
}

#[test]
fn files_come_in_the_order_asked_for_a_few_at_a_time() {
    let slow = Arc::new(Slow::default());
    let downloads = Downloads::new(true, slow.clone());
    let mut asked = urls(0..20);
    asked.insert(3, "https://repo.example/missing".into());
    let files = downloads.download(&asked, u64::MAX, &|| false);
    let mut expected: Vec<_> = (0..20).map(|n| Ok(n.to_string().into_bytes())).collect();
    expected.insert(3, Err(DownloadError::NotFound));
    assert_eq!(files, expected);
    let most = slow.most.load(Ordering::Relaxed);
    assert!(most > 1 && most <= AT_ONCE, "{most} at once");
}

#[test]
fn calls_at_once_share_how_many_files_are_fetched_at_once() {
    let slow = Arc::new(Slow::default());
    let downloads = Downloads::new(true, slow.clone());
    thread::scope(|scope| {
        for call in 0..3 {
            let downloads = downloads.clone();
            scope.spawn(move || {
                let asked = urls((0..AT_ONCE).map(|n| format!("{call}-{n}")));
                let files = downloads.download(&asked, u64::MAX, &|| false);
                assert!(files.iter().all(Result::is_ok), "{files:?}");
            });
        }
    });
    assert_eq!(slow.fetched.load(Ordering::Relaxed), 3 * AT_ONCE);
    let most = slow.most.load(Ordering::Relaxed);
    assert!(most <= AT_ONCE, "{most} at once");
}

#[test]
fn files_past_what_fits_in_the_reply_are_too_large() {
    let slow = Arc::new(Slow::default());
    let downloads = Downloads::new(true, slow.clone());
    let files = downloads.download(&urls(["aaaa", "bbbb", "cccc"]), 10, &|| false);
    let fitted = files.iter().filter(|file| file.is_ok()).count();
    let too_large = (files.iter())
        .filter(|file| **file == Err(DownloadError::TooLarge))
        .count();
    assert_eq!((fitted, too_large), (2, 1), "{files:?}");
    // No fetch is let fetch more than is left.
    assert!(slow.limits.lock().unwrap().iter().all(|limit| *limit <= 10));
}

#[test]
fn a_plugin_without_the_permission_fetches_nothing() {
    let slow = Arc::new(Slow::default());
    let downloads = Downloads::new(false, slow.clone());
    let files = downloads.download(&urls(["a", "b"]), u64::MAX, &|| false);
    assert_eq!(
        files,
        [
            Err(DownloadError::NotAllowed),
            Err(DownloadError::NotAllowed)
        ]
    );
    assert_eq!(slow.fetched.load(Ordering::Relaxed), 0);
}

#[test]
fn a_url_that_is_not_plain_is_refused_without_fetching_it() {
    let slow = Arc::new(Slow::default());
    let downloads = Downloads::new(true, slow.clone());
    let asked = [
        "http://repo.example/a".to_owned(),
        "https://repo.example/b".to_owned(),
    ];
    let files = downloads.download(&asked, u64::MAX, &|| false);
    assert_eq!(files, [Err(DownloadError::Refused), Ok(b"b".to_vec())]);
    assert_eq!(slow.fetched.load(Ordering::Relaxed), 1);
}

#[test]
fn nothing_is_fetched_once_the_server_has_stopped() {
    let slow = Arc::new(Slow::default());
    let downloads = Downloads::new(true, slow.clone());
    let stopped = AtomicBool::new(true);
    let files = downloads.download(&urls(["a"]), u64::MAX, &|| stopped.load(Ordering::Relaxed));
    assert!(
        matches!(files[..], [Err(DownloadError::Failed(_))]),
        "{files:?}"
    );
    assert_eq!(slow.fetched.load(Ordering::Relaxed), 0);
}

/// Waits until it's told to end, and never looks at whether it's cancelled, as a server that
/// says nothing has it do.
#[derive(Debug)]
struct Silent(Mutex<mpsc::Receiver<()>>);

impl Fetch for Silent {
    fn fetch(&self, _: &str, _: u64, _: &dyn Fn() -> bool) -> Result<Vec<u8>, DownloadError> {
        self.0.lock().unwrap().recv().ok();
        Ok(Vec::new())
    }
}

#[test]
fn a_download_from_a_silent_server_ends_as_the_plugins_server_stops() {
    let (_end, ended) = mpsc::channel();
    let downloads = Downloads::new(true, Arc::new(Silent(Mutex::new(ended))));
    let asked = AtomicUsize::new(0);
    let started = Instant::now();
    let files = downloads.download(&urls(["a"]), u64::MAX, &|| {
        asked.fetch_add(1, Ordering::Relaxed) > 1
    });
    assert!(
        matches!(files[..], [Err(DownloadError::Failed(_))]),
        "{files:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// A name that leads to this machine, as a project's build file could name, is refused as it's
/// looked up, before anything is sent.
#[test]
fn a_name_that_leads_to_this_machine_is_refused() {
    let started = Instant::now();
    let result = Https::default().fetch("https://localhost:9/a", MAX_FILE, &|| false);
    assert_eq!(result, Err(DownloadError::Refused));
    let result = Https::default().fetch("https://127.0.0.1:9/a", MAX_FILE, &|| false);
    assert_eq!(result, Err(DownloadError::Refused));
    assert!(started.elapsed() < Duration::from_secs(10));
}
