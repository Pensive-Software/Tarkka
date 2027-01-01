//! Files a plugin downloads, which Tarkka's own process fetches, as a plugin's host reaches no
//! network.
//!
//! The URLs come from the plugin, and it may take them from the project, such as the
//! repositories a build file names, which a pull request can change. So only plain HTTPS URLs are
//! fetched, redirects included, and never from an address on this machine or its network, which
//! is checked on the addresses connected to. Nothing is sent that says who the user is or what
//! the project is.

use std::{
    fmt::Debug,
    io::Read as _,
    net::{IpAddr, Ipv4Addr},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use plugin_protocol::DownloadError;

use crate::process::{Waited, wait_for};

/// The largest file Tarkka downloads.
pub(crate) const MAX_FILE: u64 = 128 << 20;

/// How many files a plugin's host downloads at once, across all its calls.
const AT_ONCE: usize = 8;

/// The longest URL fetched.
const MAX_URL: usize = 2048;

/// A file's bytes, or why it couldn't be downloaded.
type Downloaded = Result<Vec<u8>, DownloadError>;

/// Fetches a URL's bytes, for [`Downloads`].
pub trait Fetch: Debug + Send + Sync {
    /// The bytes at `url`, a plain HTTPS URL, up to `limit` of them, giving up once `cancelled`
    /// says to.
    fn fetch(
        &self,
        url: &str,
        limit: u64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, DownloadError>;
}

/// What a plugin's host may download, and how.
#[derive(Clone, Debug)]
pub(crate) struct Downloads {
    /// Whether the plugin has the `network` permission.
    pub allowed: bool,
    pub fetch: Arc<dyn Fetch>,
    /// How many of its downloads are going on, across its calls.
    going: Arc<(Mutex<usize>, Condvar)>,
}

impl Downloads {
    pub(crate) fn new(allowed: bool, fetch: Arc<dyn Fetch>) -> Self {
        Self {
            allowed,
            fetch,
            going: Arc::default(),
        }
    }

    /// Downloads for a plugin without the `network` permission.
    #[cfg(test)]
    pub(crate) fn none() -> Self {
        #[derive(Debug)]
        struct Nothing;
        impl Fetch for Nothing {
            fn fetch(
                &self,
                _: &str,
                _: u64,
                _: &dyn Fn() -> bool,
            ) -> Result<Vec<u8>, DownloadError> {
                Err(DownloadError::NotAllowed)
            }
        }
        Self::new(false, Arc::new(Nothing))
    }

    /// The bytes at each of `urls`, in order, fetching several at once, which together are at
    /// most `budget` bytes, giving up on any not yet done once `cancelled` says to.
    pub(crate) fn download(
        &self,
        urls: &[String],
        budget: u64,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Vec<Downloaded> {
        if !self.allowed {
            return vec![Err(DownloadError::NotAllowed); urls.len()];
        }
        let results: Vec<Mutex<Option<Downloaded>>> =
            urls.iter().map(|_| Mutex::new(None)).collect();
        let next = AtomicUsize::new(0);
        let left = AtomicU64::new(budget);
        thread::scope(|scope| {
            for _ in 0..urls.len().min(AT_ONCE) {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(url) = urls.get(index) else {
                            break;
                        };
                        let result = self.one(url, &left, cancelled);
                        *results[index]
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(result);
                    }
                });
            }
        });
        results
            .into_iter()
            .map(|result| {
                (result.into_inner())
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .unwrap_or_else(|| Err(DownloadError::Failed("it wasn't downloaded".into())))
            })
            .collect()
    }

    /// Downloads `url`, once fewer than [`AT_ONCE`] are going, taking what it's given from `left`.
    fn one(
        &self,
        url: &str,
        left: &AtomicU64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, DownloadError> {
        if !is_plain(url) {
            return Err(DownloadError::Refused);
        }
        let _going = Going::wait(&self.going);
        if cancelled() {
            return Err(DownloadError::Failed("the server stopped".into()));
        }
        // So downloads going on at once can't hold much more than the budget between them.
        let limit = MAX_FILE.min(left.load(Ordering::Relaxed));
        let bytes = self.fetch_until(url, limit, cancelled)?;
        let size = bytes.len() as u64;
        left.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
            left.checked_sub(size)
        })
        .map_err(|_| DownloadError::TooLarge)?;
        Ok(bytes)
    }
}

impl Downloads {
    /// Fetches `url` on a thread of its own, as a server that says nothing keeps it waiting, and
    /// leaves it to end by itself once `cancelled` says to give up.
    fn fetch_until(&self, url: &str, limit: u64, cancelled: &dyn Fn() -> bool) -> Downloaded {
        let (answer, answered) = mpsc::channel();
        let given_up = Arc::new(AtomicBool::new(false));
        let (fetch, url, over) = (self.fetch.clone(), url.to_owned(), given_up.clone());
        thread::Builder::new()
            .name("plugin download".into())
            .spawn(move || {
                let fetched = fetch.fetch(&url, limit, &|| over.load(Ordering::Acquire));
                answer.send(fetched).ok();
            })
            .map_err(|error| DownloadError::Failed(error.to_string()))?;
        match wait_for(&answered, cancelled) {
            Waited::Got(fetched) => fetched,
            Waited::Cancelled => {
                given_up.store(true, Ordering::Release);
                Err(DownloadError::Failed("the server stopped".into()))
            }
            Waited::Ended => Err(DownloadError::Failed("it wasn't downloaded".into())),
        }
    }
}

/// One of [`AT_ONCE`] downloads going on, until it's dropped.
struct Going<'a>(&'a (Mutex<usize>, Condvar));

impl<'a> Going<'a> {
    fn wait(going: &'a (Mutex<usize>, Condvar)) -> Self {
        let (count, freed) = going;
        let mut count = count
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *count >= AT_ONCE {
            count = freed
                .wait(count)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *count += 1;
        Self(going)
    }
}

impl Drop for Going<'_> {
    fn drop(&mut self) {
        let (count, freed) = self.0;
        *count
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) -= 1;
        freed.notify_one();
    }
}

/// Whether `url` is a plain HTTPS URL: a host, a port if any, and a path of plain parts, without
/// a user, query, fragment, `.` or `..` part, or anything encoded, as `%2F` could hide a `/`.
pub(crate) fn is_plain(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some((authority, path)) = rest.split_once('/') else {
        return false;
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    let label = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let host_plain = !host.is_empty() && host.split('.').all(label);
    let port_plain = port.is_none_or(|port| {
        !port.is_empty()
            && port.chars().all(|c| c.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|port| port != 0)
    });
    let part = |part: &str| {
        part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~+!$&'()*,;=:@".contains(c))
    };
    let parts: Vec<&str> = path.split('/').collect();
    let (last, folders) = parts.split_last().unwrap_or((&"", &[]));
    url.len() <= MAX_URL
        && host_plain
        && port_plain
        && folders
            .iter()
            .all(|folder| !folder.is_empty() && part(folder))
        && (last.is_empty() || part(last))
}

/// Whether `ip` is on the internet, rather than this machine, its network or a range set aside,
/// looking through IPv6's ways of writing an IPv4 address.
pub(crate) fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => {
            if let Some(ip) = ip.to_ipv4_mapped() {
                return is_public_v4(ip);
            }
            let [first, second, ..] = ip.segments();
            // 6to4, and NAT64's well-known prefix, which carry an IPv4 address.
            let embedded = match ip.segments() {
                [0x2002, high, low, ..] => Some(v4_from(high, low)),
                [0x64, 0xff9b, 0, 0, 0, 0, high, low] => Some(v4_from(high, low)),
                _ => None,
            };
            if let Some(ip) = embedded {
                return is_public_v4(ip);
            }
            // The internet's are all in 2000::/3.
            first & 0xe000 == 0x2000
                // Protocol assignments, 2001::/23, such as Teredo, which carries an IPv4 address,
                // and benchmarking.
                && !(first == 0x2001 && second < 0x200)
                // Documentation, 2001:db8::/32 and 3fff::/20.
                && !(first == 0x2001 && second == 0xdb8)
                && !(first == 0x3fff && second < 0x1000)
        }
    }
}

fn v4_from(high: u16, low: u16) -> Ipv4Addr {
    let [a, b] = high.to_be_bytes();
    let [c, d] = low.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        // This network, 0.0.0.0/8.
        || a == 0
        // Shared address space, as carrier-grade NAT uses, 100.64.0.0/10.
        || (a == 100 && b & 0xc0 == 64)
        // IETF protocol assignments, 192.0.0.0/24.
        || (a == 192 && b == 0 && c == 0)
        // Benchmarking, 198.18.0.0/15.
        || (a == 198 && b & 0xfe == 18)
        // Reserved, 240.0.0.0/4.
        || a >= 240)
}

/// Fetches over HTTPS from addresses on the internet only, without a proxy, which would reach
/// what it likes on the user's behalf, cookies, or anything else that would say who the user is.
#[derive(Debug)]
pub struct Https {
    agent: ureq::Agent,
}

impl Default for Https {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .proxy(None)
            .max_redirects(5)
            .user_agent("Tarkka")
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(300)))
            .build();
        let agent = ureq::Agent::with_parts(
            config,
            ureq::unversioned::transport::DefaultConnector::default(),
            PublicOnly,
        );
        Self { agent }
    }
}

impl Fetch for Https {
    fn fetch(
        &self,
        url: &str,
        limit: u64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<u8>, DownloadError> {
        let mut response = self.agent.get(url).call().map_err(error)?;
        let mut reader = response.body_mut().as_reader();
        let mut bytes = Vec::new();
        let mut buffer = vec![0; 64 << 10];
        loop {
            if cancelled() {
                return Err(DownloadError::Failed("the server stopped".into()));
            }
            let count = reader
                .read(&mut buffer)
                .map_err(|error| DownloadError::Failed(error.to_string()))?;
            if count == 0 {
                return Ok(bytes);
            }
            if (bytes.len() + count) as u64 > limit {
                return Err(DownloadError::TooLarge);
            }
            bytes.extend_from_slice(&buffer[..count]);
        }
    }
}

/// What a ureq error says of a download.
fn error(error: ureq::Error) -> DownloadError {
    match error {
        // As nothing is sent that would let a server let it in, such as a password, a server that
        // keeps it out has nothing for Tarkka, and JitPack answers 401 for what it doesn't have.
        ureq::Error::StatusCode(401 | 403 | 404 | 410) => DownloadError::NotFound,
        ureq::Error::StatusCode(code) => {
            DownloadError::Failed(format!("the server answered {code}"))
        }
        ureq::Error::RequireHttpsOnly(_) => DownloadError::Refused,
        ureq::Error::Io(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            DownloadError::Refused
        }
        ureq::Error::BodyExceedsLimit(_) => DownloadError::TooLarge,
        error => DownloadError::Failed(error.to_string()),
    }
}

/// Looks up names as the system does, keeping only addresses on the internet, so a name or a
/// redirect can't lead to this machine or its network.
#[derive(Debug)]
struct PublicOnly;

impl ureq::unversioned::resolver::Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let found = ureq::unversioned::resolver::DefaultResolver::default()
            .resolve(uri, config, timeout)?;
        let mut public = self.empty();
        for address in found.iter().filter(|address| is_public(address.ip())) {
            public.push(*address);
        }
        if public.is_empty() {
            return Err(ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "it leads to this machine or its network",
            )));
        }
        Ok(public)
    }
}

#[cfg(test)]
mod tests;
