//! The one way out to the network, and the offline switch in front of it.
//!
//! Every request this process makes goes through [`Client`]. `scripts/lint-repo.mjs` fails when another crate ships a
//! network library or opens a socket. The switch is read when a request is sent, not when the client is made, so a
//! client made before the switch went on is refused too, and turning it on ends what is under way.
//!
//! "The network" is every address, also this computer's own: a server on `localhost` may pass the text on.
//!
//! The updater uses this as well: fetch with a [`Client`] and hand the bytes over. Something that can only make its
//! requests itself has to ask [`allowed`] right before each one.

use bytes::Bytes;
use serde::Serialize;
use std::sync::LazyLock;
use std::time::Duration;
use tokio::sync::watch;

const USER_AGENT: &str = concat!("VoiceFlow/", env!("CARGO_PKG_VERSION"));

static OFFLINE: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::channel(false).0);

/// Turns the network off (`true`) or on for the whole process. Requests under way end with [`Error::Offline`].
pub fn set_offline(on: bool) {
    OFFLINE.send_replace(on);
}

pub fn is_offline() -> bool {
    *OFFLINE.borrow()
}

/// `Err(Error::Offline)` while the switch is on.
pub fn allowed() -> Result<(), Error> {
    if is_offline() { Err(Error::Offline) } else { Ok(()) }
}

async fn switched_on(mut switch: watch::Receiver<bool>) {
    // Only an error if the switch itself were gone, and it is a static.
    let _ = switch.wait_for(|offline| *offline).await;
}

/// Runs `work` unless the switch is on, and drops it (which closes its connection) the moment the switch goes on.
async fn while_online<T>(work: impl Future<Output = Result<T, reqwest::Error>>) -> Result<T, Error> {
    tokio::select! {
        biased;
        () = switched_on(OFFLINE.subscribe()) => Err(Error::Offline),
        done = work => done.map_err(Error::Http),
    }
}

#[derive(Debug)]
pub enum Error {
    /// The user turned the network off.
    Offline,
    Http(reqwest::Error),
}

impl Error {
    pub fn is_timeout(&self) -> bool {
        matches!(self, Error::Http(e) if e.is_timeout())
    }

    /// The same error without the address in its text.
    pub fn without_url(self) -> Error {
        match self {
            Error::Http(e) => Error::Http(e.without_url()),
            Error::Offline => Error::Offline,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Offline => f.write_str("“Stay offline” is on in Settings, so VoiceFlow did not use the network."),
            Error::Http(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Offline => None,
            Error::Http(e) => e.source(),
        }
    }
}

pub struct Client(reqwest::Client);

/// A small Linux system may have no certificates, and then no client can be made, which once ended the app at its start.
/// Mozilla's list stands in for them.
#[cfg(target_os = "linux")]
fn with_own_roots(b: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    b.tls_certs_merge(
        webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().filter_map(|c| reqwest::Certificate::from_der(c).ok()),
    )
}

#[cfg(not(target_os = "linux"))]
fn with_own_roots(b: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    b
}

impl Client {
    /// `connect`: how long a connection may take. `read`: how long a reply may pause, if there is a limit.
    pub fn new(connect: Duration, read: Option<Duration>) -> Client {
        let builder = || {
            let b = reqwest::Client::builder().user_agent(USER_AGENT).connect_timeout(connect);
            if let Some(read) = read { b.read_timeout(read) } else { b }
        };
        Client(builder().build().or_else(|_| with_own_roots(builder()).build()).unwrap_or_default())
    }

    pub fn get(&self, url: &str) -> Request {
        Request(self.0.get(url))
    }

    pub fn post(&self, url: &str) -> Request {
        Request(self.0.post(url))
    }
}

pub struct Request(reqwest::RequestBuilder);

impl Request {
    pub fn header(self, name: &str, value: &str) -> Request {
        Request(self.0.header(name, value))
    }

    pub fn bearer(self, key: &str) -> Request {
        Request(self.0.bearer_auth(key))
    }

    pub fn query(self, pairs: &[(&str, &str)]) -> Request {
        let (client, request) = self.0.build_split();
        match request {
            Ok(mut request) => {
                request.url_mut().query_pairs_mut().extend_pairs(pairs);
                Request(reqwest::RequestBuilder::from_parts(client, request))
            }
            // A request that can't be built says so when it is sent: this address fails the same way again.
            Err(_) => Request(client.get("")),
        }
    }

    pub fn json(self, body: &impl Serialize) -> Request {
        Request(self.0.json(body))
    }

    /// For the whole exchange, the reply included.
    pub fn timeout(self, t: Duration) -> Request {
        Request(self.0.timeout(t))
    }

    pub async fn send(self) -> Result<Response, Error> {
        while_online(self.0.send()).await.map(Response)
    }
}

pub struct Response(reqwest::Response);

impl Response {
    pub fn status(&self) -> u16 {
        self.0.status().as_u16()
    }

    pub fn content_length(&self) -> Option<u64> {
        self.0.content_length()
    }

    pub async fn text(self) -> Result<String, Error> {
        while_online(self.0.text()).await
    }

    /// The next piece of the body, `None` at its end.
    pub async fn chunk(&mut self) -> Result<Option<Bytes>, Error> {
        while_online(self.0.chunk()).await
    }
}
