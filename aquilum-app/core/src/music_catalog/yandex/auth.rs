use super::{Client, Error, SCOPE, secret_valid, transport::status};
use serde::Deserialize;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub const VERIFICATION_URL: &str = "https://oauth.yandex.ru/device";

/// A code belongs to one app and one login attempt. Only the user code is
/// exposed; the machine code is not logged, serialized or displayed.
pub struct DeviceLogin {
    client_id: String,
    device_code: Zeroizing<String>,
    user_code: String,
    interval: Duration,
    expires_at: Instant,
    next_at: Instant,
    finished: bool,
}
impl DeviceLogin {
    pub fn user_code(&self) -> &str { &self.user_code }
    pub fn next_poll_after(&self) -> Duration {
        self.next_at.saturating_duration_since(Instant::now())
    }
    pub fn expires_after(&self) -> Duration {
        self.expires_at.saturating_duration_since(Instant::now())
    }
    fn check(&self, client_id: &str, now: Instant) -> Result<bool, Error> {
        if self.client_id != client_id { return Err(Error::WrongClient); }
        if self.finished { return Err(Error::LoginFinished); }
        if now >= self.expires_at { return Err(Error::LoginExpired); }
        Ok(now >= self.next_at)
    }
}

/// Secrets are process-local and zeroized on drop. A native host may bind
/// an OS credential store later; never put these values in settings or logs.
pub struct Session {
    pub(super) client_id: String,
    pub(super) access: Zeroizing<String>,
    refresh: Option<Zeroizing<String>>,
    pub(super) expires_in: u64,
    pub(super) issued: Instant,
}
impl Session {
    pub fn expires_after(&self) -> Duration {
        Duration::from_secs(self.expires_in).saturating_sub(self.issued.elapsed())
    }
    pub fn can_refresh(&self) -> bool { self.refresh.is_some() }
}
pub enum LoginPoll { Waiting, Pending, Authorized(Session) }

#[derive(Deserialize)]
struct Codes {
    device_code: String,
    user_code: String,
    verification_url: String,
    interval: u64,
    expires_in: u64,
}
fn codes(body: &[u8], client_id: &str, now: Instant) -> Result<DeviceLogin, Error> {
    let raw: Codes = serde_json::from_slice(body).map_err(|_| Error::InvalidResponse)?;
    let device_code = Zeroizing::new(raw.device_code);
    if !secret_valid(&device_code) || raw.user_code.is_empty() || raw.user_code.len() > 32 ||
        !raw.user_code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') ||
        raw.verification_url != VERIFICATION_URL ||
        !(1..=600).contains(&raw.interval) || !(1..=600).contains(&raw.expires_in) {
        return Err(Error::InvalidResponse);
    }
    let interval = Duration::from_secs(raw.interval);
    Ok(DeviceLogin { client_id: client_id.to_owned(), device_code, user_code:raw.user_code,
        interval, expires_at:now+Duration::from_secs(raw.expires_in),
        next_at:now+interval, finished:false })
}

#[derive(Deserialize)]
struct Tokens {
    token_type: String,
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    scope: Option<String>,
}
fn tokens(body: &[u8], client_id: &str) -> Result<Session, Error> {
    let raw: Tokens = serde_json::from_slice(body).map_err(|_| Error::InvalidResponse)?;
    let access = Zeroizing::new(raw.access_token);
    let refresh = raw.refresh_token.map(Zeroizing::new);
    if !raw.token_type.eq_ignore_ascii_case("bearer") || !secret_valid(&access) ||
        refresh.as_ref().is_some_and(|s| !secret_valid(s)) || raw.expires_in==0 {
        return Err(Error::InvalidResponse);
    }
    if raw.scope.as_deref().is_some_and(|scope| SCOPE.split_ascii_whitespace()
        .any(|wanted| !scope.split_ascii_whitespace().any(|got| wanted==got))) {
        return Err(Error::AccessDenied);
    }
    Ok(Session { client_id:client_id.to_owned(), access, refresh,
        expires_in:raw.expires_in, issued:Instant::now() })
}

#[derive(Deserialize)]
struct Failure { error: String }
fn oauth_error(body: &[u8]) -> Result<String, Error> {
    serde_json::from_slice::<Failure>(body).map(|v| v.error).map_err(|_| Error::InvalidResponse)
}
fn rejected(body: &[u8], code: u16) -> Error {
    match oauth_error(body).as_deref() {
        Ok("expired_token" | "bad_verification_code" | "invalid_grant") => Error::LoginExpired,
        Ok("invalid_client" | "unauthorized_client" | "invalid_scope" | "access_denied") => Error::AccessDenied,
        _ => status(code),
    }
}

impl Client {
    pub fn begin_device_login(&self, device_id: &str) -> Result<DeviceLogin, Error> {
        if !(6..=50).contains(&device_id.len()) || !device_id.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::InvalidConfiguration);
        }
        let (code,body) = self.post_oauth("/device/code",&[
            ("client_id",&self.credentials.client_id),("device_id",device_id),
            ("device_name","Akula"),("scope",SCOPE)])?;
        if code!=200 { return Err(rejected(&body,code)); }
        codes(&body,&self.credentials.client_id,Instant::now())
    }

    pub fn poll_device_login(&self, login: &mut DeviceLogin) -> Result<LoginPoll, Error> {
        let now=Instant::now();
        if !login.check(&self.credentials.client_id,now)? { return Ok(LoginPoll::Waiting); }
        login.next_at=now+login.interval;
        let result=self.post_oauth("/token",&[
            ("grant_type","device_code"),("code",login.device_code.as_str()),
            ("client_id",&self.credentials.client_id),
            ("client_secret",self.credentials.client_secret.as_str())]);
        let (code,body)=match result {
            Ok(v)=>v,
            Err(Error::Network | Error::ProviderUnavailable)=>{
                login.next_at=Instant::now()+login.interval;
                return Ok(LoginPoll::Pending);
            },
            Err(error)=>{login.finished=true;return Err(error);}
        };
        // Space polls from response completion, not the request start.
        login.next_at=Instant::now()+login.interval;
        if Instant::now()>=login.expires_at {
            login.finished=true;return Err(Error::LoginExpired);
        }
        if code==200 {
            login.finished=true;
            return tokens(&body,&self.credentials.client_id).map(LoginPoll::Authorized);
        }
        match oauth_error(&body).as_deref() {
            Ok("authorization_pending")=>Ok(LoginPoll::Pending),
            Ok("slow_down")=>{
                login.interval+=Duration::from_secs(5);
                login.next_at=Instant::now()+login.interval;
                Ok(LoginPoll::Pending)
            }
            _=>{login.finished=true;Err(rejected(&body,code))}
        }
    }

    pub fn refresh(&self, session: &mut Session) -> Result<(), Error> {
        if session.client_id!=self.credentials.client_id {return Err(Error::WrongClient);}
        let refresh=session.refresh.as_ref().ok_or(Error::AccessExpired)?;
        let (code,body)=self.post_oauth("/token",&[
            ("grant_type","refresh_token"),("refresh_token",refresh.as_str()),
            ("client_id",&self.credentials.client_id),
            ("client_secret",self.credentials.client_secret.as_str())])?;
        if code!=200 {return Err(rejected(&body,code));}
        let mut next=tokens(&body,&self.credentials.client_id)?;
        if next.refresh.is_none(){next.refresh=session.refresh.take();}
        *session=next;Ok(())
    }

    /// Consumes the local session even if server revocation fails; the caller
    /// must distinguish a local sign-out from acknowledged remote revocation.
    pub fn revoke(&self, session: Session) -> Result<(), Error> {
        if session.client_id!=self.credentials.client_id {return Err(Error::WrongClient);}
        let (code,body)=self.post_oauth("/revoke_token",&[
            ("access_token",session.access.as_str()),("client_id",&self.credentials.client_id),
            ("client_secret",self.credentials.client_secret.as_str())])?;
        if code!=200 {return Err(rejected(&body,code));}
        let v:serde_json::Value=serde_json::from_slice(&body).map_err(|_|Error::InvalidResponse)?;
        if v.get("status").and_then(|v|v.as_str())!=Some("ok"){return Err(Error::InvalidResponse);}
        Ok(())
    }
}

#[cfg(test)] mod tests;
