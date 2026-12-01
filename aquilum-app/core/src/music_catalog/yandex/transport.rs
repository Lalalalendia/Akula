use super::{Client, Error, Session, API, OAUTH};
use std::io::Read;
use zeroize::Zeroizing;

const OAUTH_MAX: usize = 16 * 1024;
const API_MAX: usize = super::super::MAX_RESPONSE_BYTES;

pub(super) fn status(code: u16) -> Error {
    match code {
        401 | 403 | 451 => Error::AccessDenied,
        429 => Error::RateLimited,
        500..=599 => Error::ProviderUnavailable,
        other => Error::UnexpectedHttp(other),
    }
}

fn body(response: ureq::Response, max: usize) -> Result<Zeroizing<Vec<u8>>, Error> {
    let mut bytes = Zeroizing::new(Vec::new());
    response.into_reader().take((max + 1) as u64).read_to_end(&mut bytes)
        .map_err(|_| Error::Network)?;
    if bytes.len() > max { return Err(Error::ResponseTooLarge); }
    Ok(bytes)
}

impl Client {
    /// Only the internally selected fixed OAuth routes. Do not log request
    /// form or raw response, even on an OAuth error.
    pub(super) fn post_oauth(&self, path: &'static str, form: &[(&str,&str)])
        -> Result<(u16,Zeroizing<Vec<u8>>), Error>
    {
        let request = self.http.post(&format!("{OAUTH}{path}"))
            .set("Accept","application/json");
        let response = match request.send_form(form) {
            Ok(r) | Err(ureq::Error::Status(_,r)) => r,
            Err(ureq::Error::Transport(_)) => return Err(Error::Network),
        };
        let code = response.status();
        if !matches!(code,200|400|401|403) { return Err(status(code)); }
        Ok((code,body(response,OAUTH_MAX)?))
    }

    /// The bearer goes only to the fixed Music API origin. No redirects,
    /// arbitrary caller URL, borrowed official client identity or retry.
    pub(super) fn get(&self, session: &Session, path: &str, query: &[(&str,&str)])
        -> Result<Zeroizing<Vec<u8>>, Error>
    {
        self.check(session)?;
        let authorization = Zeroizing::new(format!("OAuth {}",session.access.as_str()));
        let mut req = self.http.get(&format!("{API}{path}"))
            .set("Accept","application/json")
            .set("Authorization",authorization.as_str());
        for (k,v) in query { req = req.query(k,v); }
        let response = match req.call() {
            Ok(r) if r.status()==200 => r,
            Ok(r) => return Err(status(r.status())),
            Err(ureq::Error::Status(code,_)) => return Err(status(code)),
            Err(ureq::Error::Transport(_)) => return Err(Error::Network),
        };
        body(response,API_MAX)
    }
}
