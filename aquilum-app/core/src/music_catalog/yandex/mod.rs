//! Yandex Music client: device OAuth, authenticated catalog and stream access.
//! The protocol follows yamusic-rs 1.1.11. Credentials belong to the authorized
//! integration and are supplied at runtime, never borrowed from another app.
//! Blocking HTTP methods belong on a background owner, not the native UI.
mod auth;
mod transport;
mod stream;
#[cfg(test)] mod tests;

use super::{CatalogError, SearchResults, parse_search};
use serde::Deserialize;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;
pub use auth::{DeviceLogin, LoginPoll, Session, VERIFICATION_URL};
pub use stream::{AudioStream, MAX_AUDIO_BYTES};

const SCOPE: &str = "music:content music:read";
const API: &str = "https://api.music.yandex.net";
const OAUTH: &str = "https://oauth.yandex.ru";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidConfiguration,
    InvalidQuery,
    InvalidTrack,
    LoginExpired,
    LoginFinished,
    WrongClient,
    AccessExpired,
    AccessDenied,
    RateLimited,
    ProviderUnavailable,
    Network,
    UnexpectedHttp(u16),
    ResponseTooLarge,
    InvalidResponse,
    Catalog(CatalogError),
    StreamUnavailable,
    Cancelled,
    Io,
}

pub struct Credentials {
    client_id: String,
    client_secret: Zeroizing<String>,
    stream_signing_key: Option<Zeroizing<String>>,
}

impl Credentials {
    /// Only credentials assigned or explicitly authorized for this integration.
    /// No Debug, Clone, Serialize or compiled-in provider credentials.
    pub fn new(client_id: String, client_secret: String) -> Result<Self, Error> {
        let client_secret = Zeroizing::new(client_secret);
        if !(4..=128).contains(&client_id.len()) ||
            !client_id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_')) ||
            !secret_valid(&client_secret) {
            return Err(Error::InvalidConfiguration);
        }
        Ok(Self { client_id, client_secret, stream_signing_key: None })
    }

    /// The provider's authorized signing material, if issued to this client.
    /// A missing key disables stream resolution, not catalog or login.
    pub fn with_stream_key(mut self, key: String) -> Result<Self, Error> {
        let key = Zeroizing::new(key);
        if !secret_valid(&key) { return Err(Error::InvalidConfiguration); }
        self.stream_signing_key = Some(key);
        Ok(self)
    }
}

fn secret_valid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 4096 && s.bytes().all(|b| b.is_ascii_graphic())
}

pub struct Client {
    credentials: Credentials,
    http: ureq::Agent,
}
impl Client {
    pub fn new(credentials: Credentials) -> Self {
        Self { credentials, http: ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .redirects(0)
            .user_agent("Akula Music")
            .build() }
    }

    fn check(&self, session: &Session) -> Result<(), Error> {
        if session.client_id != self.credentials.client_id { return Err(Error::WrongClient); }
        if session.issued.elapsed() >= Duration::from_secs(session.expires_in) {
            return Err(Error::AccessExpired);
        }
        Ok(())
    }

    pub fn search(&self, session: &Session, query: &str, kind: SearchKind, page: u32)
        -> Result<SearchResults, Error>
    {
        self.check(session)?;
        let query = query.trim();
        if query.is_empty() || query.len() > 256 || query.chars().any(|c| c.is_control() ||
            matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) || page > 1_000 {
            return Err(Error::InvalidQuery);
        }
        let page = page.to_string();
        let body = self.get(session, "/search", &[("text",query),("type",kind.as_str()),
            ("page",&page),("nocorrect","false")])?;
        parse_search(&body).map_err(Error::Catalog)
    }

    pub fn account(&self, session: &Session) -> Result<Account, Error> {
        self.check(session)?;
        let body = self.get(session, "/account/status", &[])?;
        parse_account(&body)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchKind { All, Track, Artist, Album, Playlist }
impl SearchKind {
    fn as_str(self) -> &'static str {
        match self { Self::All=>"all", Self::Track=>"track", Self::Artist=>"artist",
            Self::Album=>"album", Self::Playlist=>"playlist" }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Account { pub id: String, pub login: Option<String>, pub has_plus: Option<bool> }

#[derive(Deserialize)]
struct Envelope<T> { result: T }
#[derive(Deserialize)]
struct AccountResult { account: AccountRow, plus: Option<Plus> }
#[derive(Deserialize)]
struct AccountRow { uid: serde_json::Value, login: Option<String> }
#[derive(Deserialize)]
struct Plus { #[serde(rename="hasPlus")] has_plus: Option<bool> }

fn parse_account(body: &[u8]) -> Result<Account, Error> {
    let v: Envelope<AccountResult> = serde_json::from_slice(body).map_err(|_| Error::InvalidResponse)?;
    let id = super::id(&v.result.account.uid,false).map_err(|_| Error::InvalidResponse)?;
    let login = v.result.account.login;
    if login.as_ref().is_some_and(|s| s.len() > 256 || s.chars().any(char::is_control)) {
        return Err(Error::InvalidResponse);
    }
    Ok(Account { id, login, has_plus: v.result.plus.and_then(|v| v.has_plus) })
}
