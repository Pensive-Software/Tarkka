//! Asks GitHub's API a question, or to change something, and reads the answer, or the
//! [`ForgeProblem`] or [`WriteProblem`] that kept it from answering.

use std::{
    fmt,
    io::{self, Read},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow, bail};
use model::{ForgeProblem, ForgeRepository, WriteProblem};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use ureq::{
    SendBody,
    http::{HeaderValue, header},
};

use crate::{
    downloads::Downloads,
    pictures::Pictures,
    token::{Token, Tokens},
};

/// How long to wait when GitHub refuses a burst of requests without saying for how long, which its
/// documentation asks for.
const BURST_WAIT: Duration = Duration::from_secs(60);

/// The header that picks the REST API's version. The one GitHub takes without it can't merge a stack.
const REST_VERSION: (&str, &str) = ("X-GitHub-Api-Version", "2026-03-10");

pub(crate) enum Request {
    /// A GraphQL query or mutation, as the JSON to send.
    Query(String),
    /// Reads this path of the REST API.
    Get(String),
    /// Has this path of the REST API work something out from the JSON to send. It changes nothing.
    Post(String, String),
    /// Changes something at this path of the REST API, with the JSON to send.
    Put(String, String),
}

/// Who the token belongs to, as a path of the REST API. That's counted apart from queries, so it
/// still works once those have run out.
const ME: &str = "user";

/// What GitHub sent back, whatever its status.
#[derive(Clone, Debug, Default)]
pub(crate) struct Reply {
    pub status: u16,
    pub body: String,
    /// How many seconds to wait, once it has had too many requests at once.
    pub retry_after: Option<u64>,
    /// How much of the hour's limit is left.
    pub remaining: Option<u64>,
    /// When the hour ends, in seconds since 1970.
    pub reset: Option<u64>,
}

/// Why there's no answer to a request.
#[derive(Debug)]
pub(crate) enum NoAnswer {
    /// GitHub didn't do what it asked.
    Refused(anyhow::Error),
    /// GitHub may have done it. It got the request, and no answer came back that says.
    Unclear(anyhow::Error),
}

impl From<anyhow::Error> for NoAnswer {
    fn from(error: anyhow::Error) -> Self {
        Self::Refused(error)
    }
}

impl From<ForgeProblem> for NoAnswer {
    fn from(problem: ForgeProblem) -> Self {
        Self::Refused(problem.into())
    }
}

impl From<NoAnswer> for anyhow::Error {
    fn from(none: NoAnswer) -> Self {
        match none {
            NoAnswer::Refused(error) | NoAnswer::Unclear(error) => error,
        }
    }
}

/// Carries a request to GitHub, or in a test to an invented answer.
pub(crate) trait Transport: fmt::Debug + Send + Sync {
    fn send(&self, token: &Token, request: Request) -> Result<Reply, NoAnswer>;

    /// Waits before asking the same again.
    fn pause(&self, pause: Duration) {
        thread::sleep(pause);
    }
}

#[derive(Debug)]
pub(crate) struct Api {
    tokens: Tokens,
    transport: Box<dyn Transport>,
    pub pictures: Pictures,
    pub downloads: Downloads,
}

/// What GitHub has on a repository, and the name the person looking goes by there.
pub(crate) struct About<T> {
    pub me: String,
    pub repository: T,
}

#[derive(Deserialize)]
struct AboutAnswer<T> {
    viewer: UserAnswer,
    repository: Option<T>,
}

#[derive(Deserialize)]
struct UserAnswer {
    login: String,
}

/// The JSON a query is answered with.
#[derive(Deserialize)]
struct Answer<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Vec<ErrorAnswer>,
}

/// What a mutation gives, once it's done.
#[derive(Deserialize)]
struct ChangeAnswer<T> {
    changed: Option<T>,
}

/// One thing GitHub couldn't answer. The rest of the data can still be there.
#[derive(Deserialize)]
struct ErrorAnswer {
    #[serde(rename = "type")]
    kind: Option<String>,
    message: String,
}

/// The token may not ask for part of a query, such as a team's name, which takes `read:org`.
#[derive(Debug)]
pub(crate) struct MissingScope(String);

impl fmt::Display for MissingScope {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MissingScope {}

impl ErrorAnswer {
    /// Whether it's only about something the token can't see. Anything else, such as GitHub running
    /// out of time, leaves a null that would read as if there was nothing.
    fn is_unseen(&self) -> bool {
        matches!(self.kind.as_deref(), Some("NOT_FOUND" | "FORBIDDEN"))
    }

    fn is_limit(&self) -> bool {
        self.kind.as_deref() == Some("RATE_LIMITED") || self.message.contains("rate limit")
    }

    /// Why GitHub didn't make a change. When it can't say what kind of error it is, it broke down
    /// partway.
    fn kept_from_changing(&self, token: &Token) -> anyhow::Error {
        match self.kind.as_deref() {
            None => perhaps_changed(&anyhow!("{}", self.message)),
            Some("NOT_FOUND") => WriteProblem::Gone.into(),
            // `FORBIDDEN` alone can also be about the person.
            Some("FORBIDDEN") if is_out_of_reach(&self.message) => read_only(token).into(),
            Some("INSUFFICIENT_SCOPES") => read_only(token).into(),
            Some(_) if self.message.is_empty() => anyhow!("GitHub refused it without a reason"),
            Some(_) => anyhow!("GitHub refused it: {}", self.message),
        }
    }
}

impl Api {
    pub(crate) fn new(tokens: Tokens, transport: impl Transport + 'static) -> Self {
        Self {
            tokens,
            transport: Box::new(transport),
            pictures: Pictures::default(),
            downloads: Downloads::default(),
        }
    }

    /// The answer to a GraphQL query. What the token can't see is null in it.
    pub(crate) fn ask<T: DeserializeOwned>(&self, query: &str, variables: Value) -> Result<T> {
        self.ask_with(&self.tokens.token()?, query, variables)
    }

    /// The answer to a query about `repository`, which has to ask for `viewer { login }` too and
    /// find the repository by `$owner` and `$name`.
    pub(crate) fn ask_about<T: DeserializeOwned>(
        &self,
        repository: &ForgeRepository,
        query: &str,
        mut variables: Value,
    ) -> Result<About<T>> {
        let (owner, name) = repository.path.split_once('/').unwrap_or_default();
        variables["owner"] = owner.into();
        variables["name"] = name.into();
        let token = self.tokens.token()?;
        let seen: AboutAnswer<T> = self.ask_with(&token, query, variables)?;
        let me = seen.viewer.login;
        match seen.repository {
            Some(repository) => Ok(About { me, repository }),
            None => Err(ForgeProblem::Hidden {
                me: me.into(),
                token: token.source,
            }
            .into()),
        }
    }

    /// Runs one mutation, such as `resolveReviewThread`, and gives the fields of `read` from what it
    /// gives back.
    pub(crate) fn change<T: DeserializeOwned>(
        &self,
        mutation: &str,
        input: Value,
        read: &str,
    ) -> Result<T> {
        let token = self.tokens.token()?;
        let (first, rest) = mutation.split_at(1);
        let query = format!(
            "mutation Change($input: {}{rest}Input!) {{ changed: {mutation}(input: $input) {{ {read} }} }}",
            first.to_uppercase(),
        );
        let answer = self.answer::<ChangeAnswer<T>>(&token, &query, json!({ "input": input }));
        let answer = answer.map_err(|error| match error {
            NoAnswer::Refused(error) => error,
            NoAnswer::Unclear(error) => perhaps_changed(&error),
        })?;
        if let Some(error) = answer.errors.first() {
            return Err(error.kept_from_changing(&token));
        }
        let changed = answer.data.and_then(|data| data.changed);
        changed.ok_or_else(|| WriteProblem::Unanswered.into())
    }

    fn ask_with<T: DeserializeOwned>(
        &self,
        token: &Token,
        query: &str,
        variables: Value,
    ) -> Result<T> {
        let answer: Answer<T> = self.answer(token, query, variables)?;
        let scope = |fault: &&ErrorAnswer| fault.kind.as_deref() == Some("INSUFFICIENT_SCOPES");
        if let Some(fault) = answer.errors.iter().find(scope) {
            return Err(MissingScope(fault.message.clone()).into());
        }
        match answer.data {
            Some(data) if answer.errors.iter().all(ErrorAnswer::is_unseen) => Ok(data),
            _ => {
                let said = answer.errors.iter().map(|fault| fault.message.as_str());
                let said: Vec<_> = said.collect();
                bail!("GitHub couldn't answer: {}", said.join(" "));
            }
        }
    }

    /// What GitHub answers, unless it refuses the token or takes no more requests for now.
    fn answer<T: DeserializeOwned>(
        &self,
        token: &Token,
        query: &str,
        variables: Value,
    ) -> Result<Answer<T>, NoAnswer> {
        let body = json!({ "query": query, "variables": variables }).to_string();
        let reply = self.send(token, Request::Query(body))?;
        if reply.status != 200 {
            return Err(NoAnswer::Refused(reply.error()));
        }
        let read = |body: &str| {
            let answer: Value = serde_json::from_str(body)?;
            self.pictures.keep_addresses(&answer);
            serde_json::from_value(answer)
        };
        let answer = read(&reply.body).context("couldn't read GitHub's answer");
        let answer: Answer<T> = answer.map_err(NoAnswer::Unclear)?;
        if answer.errors.iter().any(ErrorAnswer::is_limit) {
            let problem = self.limit(token, &reply);
            return Err(problem.unwrap_or_else(|| wait(BURST_WAIT)).into());
        }
        Ok(answer)
    }

    /// What GitHub's REST API sends back, for what GraphQL can't do. It can still have refused.
    pub(crate) fn rest(&self, request: Request) -> Result<Reply, NoAnswer> {
        self.send(&self.tokens.token()?, request)
    }

    /// What GitHub sends back, unless it refuses the token, takes no more requests for now or broke
    /// down.
    fn send(&self, token: &Token, request: Request) -> Result<Reply, NoAnswer> {
        let reply = self.transport.send(token, request)?;
        match reply.status {
            200..300 => Ok(reply),
            401 => {
                let token = token.source;
                Err(ForgeProblem::Refused { token }.into())
            }
            500.. => Err(NoAnswer::Unclear(reply.error())),
            // What any other answer says of a limit is about the next request.
            403 | 429 => match self.limit(token, &reply) {
                Some(problem) => Err(problem.into()),
                None => Ok(reply),
            },
            _ => Ok(reply),
        }
    }

    pub(crate) fn pause(&self, pause: Duration) {
        self.transport.pause(pause);
    }

    /// The problem of a refusal that [`is_out_of_reach`].
    pub(crate) fn read_only(&self) -> Result<WriteProblem> {
        Ok(read_only(&self.tokens.token()?))
    }

    /// The limit `reply` says was reached, if it's about one.
    fn limit(&self, token: &Token, reply: &Reply) -> Option<ForgeProblem> {
        if let Some(seconds) = reply.retry_after {
            return Some(wait(Duration::from_secs(seconds)));
        }
        if let (Some(0), Some(reset)) = (reply.remaining, reply.reset) {
            return Some(ForgeProblem::RateLimited {
                until: UNIX_EPOCH + Duration::from_secs(reset),
                me: self.me(token).map(Into::into),
            });
        }
        let burst = matches!(reply.status, 403 | 429) && reply.body.contains("rate limit");
        burst.then(|| wait(BURST_WAIT))
    }

    fn me(&self, token: &Token) -> Option<String> {
        let reply = self.transport.send(token, Request::Get(ME.into())).ok()?;
        let me: UserAnswer = serde_json::from_str(&reply.body).ok()?;
        Some(me.login)
    }
}

/// [`WriteProblem::Unanswered`], because of `error`. That's only told in words, so nobody takes it for
/// a [`ForgeProblem`], after which nothing has changed.
pub(crate) fn perhaps_changed(error: &anyhow::Error) -> anyhow::Error {
    anyhow!("{error:#}").context(WriteProblem::Unanswered)
}

/// A limit on bursts, which ends after `delay`. Asking who is signed in would add to the burst.
fn wait(delay: Duration) -> ForgeProblem {
    ForgeProblem::RateLimited {
        until: SystemTime::now() + delay,
        me: None,
    }
}

/// Whether GitHub refused a change in the words it has for a token made for some repositories or
/// permissions.
pub(crate) fn is_out_of_reach(said: &str) -> bool {
    said.contains("not accessible by")
}

fn read_only(token: &Token) -> WriteProblem {
    WriteProblem::ReadOnly {
        token: token.source,
    }
}

impl Reply {
    /// Its status, with the reason if it has one.
    fn error(&self) -> anyhow::Error {
        #[derive(Deserialize)]
        struct RefusalAnswer {
            message: String,
        }
        let said = serde_json::from_str(&self.body);
        let said = said.map_or_else(
            |_| String::new(),
            |RefusalAnswer { message }| format!(": {message}"),
        );
        anyhow!("GitHub answered {}{said}", self.status)
    }
}

/// The real GitHub.
#[derive(Debug)]
pub(crate) struct Http {
    agent: ureq::Agent,
    address: String,
}

impl Default for Http {
    fn default() -> Self {
        Self::at("https://api.github.com")
    }
}

impl Http {
    fn at(address: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .http_status_as_error(false)
            .user_agent("Tarkka")
            .timeout_connect(Some(Duration::from_secs(15)))
            // GitHub gives up on a query after 10 seconds itself.
            .timeout_global(Some(Duration::from_secs(60)));
        Self {
            agent: config.build().into(),
            address: address.into(),
        }
    }
}

impl Transport for Http {
    fn send(&self, token: &Token, request: Request) -> Result<Reply, NoAnswer> {
        let bearer = HeaderValue::from_str(&format!("Bearer {}", token.value));
        // Its error doesn't say what's in the token, only that it can't be sent.
        let mut bearer = bearer.context("the token has characters no token can have")?;
        bearer.set_sensitive(true);
        let body = match &request {
            Request::Query(body) | Request::Post(_, body) | Request::Put(_, body) => body.as_str(),
            Request::Get(_) => "",
        };
        let mut body = Outgoing {
            left: body.as_bytes(),
            sent: false,
        };
        let address = |path: &str| format!("{}/{path}", self.address);
        let write = match &request {
            Request::Get(path) => Err(self.agent.get(address(path))),
            Request::Query(_) => Ok(self.agent.post(address("graphql"))),
            Request::Post(path, _) => Ok(self.agent.post(address(path))),
            Request::Put(path, _) => Ok(self.agent.put(address(path))),
        };
        let response = match write {
            Err(read) => read
                .header(header::AUTHORIZATION, bearer)
                .header(REST_VERSION.0, REST_VERSION.1)
                .call(),
            Ok(write) => write
                .header(header::AUTHORIZATION, bearer)
                .header(REST_VERSION.0, REST_VERSION.1)
                .header(header::CONTENT_LENGTH, body.left.len())
                .content_type("application/json")
                .send(SendBody::from_reader(&mut body)),
        };
        let no_answer = |error| match body.sent {
            true => NoAnswer::Unclear(unreachable(error)),
            false => NoAnswer::Refused(unreachable(error)),
        };
        let mut response = response.map_err(no_answer)?;
        let number = |name| {
            let value = response.headers().get(name)?;
            value.to_str().ok()?.parse().ok()
        };
        Ok(Reply {
            status: response.status().as_u16(),
            retry_after: number("retry-after"),
            remaining: number("x-ratelimit-remaining"),
            reset: number("x-ratelimit-reset"),
            body: response.body_mut().read_to_string().map_err(no_answer)?,
        })
    }
}

/// The body of a request, which knows whether any of it was sent. The connection is there by the
/// time it's read, so GitHub can't have got a request that failed before.
struct Outgoing<'a> {
    left: &'a [u8],
    sent: bool,
}

impl Read for Outgoing<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.sent = true;
        self.left.read(buffer)
    }
}

/// [`ForgeProblem::Offline`] when `error` is about the way to GitHub. A TLS error is, since a
/// network that wants a sign-in first answers in GitHub's place.
fn unreachable(error: ureq::Error) -> anyhow::Error {
    use ureq::Error::{
        BodyStalled, ConnectProxyFailed, ConnectionFailed, HostNotFound, Io, Rustls, Timeout, Tls,
    };
    match error {
        BodyStalled
        | ConnectProxyFailed(_)
        | ConnectionFailed
        | HostNotFound
        | Io(_)
        | Rustls(_)
        | Timeout(_)
        | Tls(_) => ForgeProblem::Offline.into(),
        error => anyhow::Error::new(error).context("couldn't ask GitHub"),
    }
}

#[cfg(test)]
mod tests;
