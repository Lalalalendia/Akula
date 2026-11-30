//! Non-shipping MUSIC-12b witness. Only the ignored manual test uses the
//! network, for one fixed public query with no account, token or copied
//! client identity. No credentials, writes, retries or redirects.
use serde_json::Value;
use std::io::Read;
use std::time::Duration;

const ENDPOINT: &str = "https://api.music.yandex.net/search?text=Queen&type=track&page=0";
const MAX_BODY: usize = 1024 * 1024;
const MAX_RESULTS: usize = 100;

#[derive(Debug, PartialEq, Eq)]
enum WitnessError {
    AccessDenied,
    RateLimited,
    UnexpectedHttp(u16),
    Network,
    TooLarge,
    InvalidJson,
    SchemaMismatch,
    Empty,
}

fn status(code: u16) -> Result<(), WitnessError> {
    match code {
        200 => Ok(()),
        401 | 403 => Err(WitnessError::AccessDenied),
        429 => Err(WitnessError::RateLimited),
        other => Err(WitnessError::UnexpectedHttp(other)),
    }
}

fn bounded_body(reader: impl Read) -> Result<Vec<u8>, WitnessError> {
    let mut body = Vec::new();
    reader
        .take((MAX_BODY + 1) as u64)
        .read_to_end(&mut body)
        .map_err(|_| WitnessError::Network)?;
    if body.len() > MAX_BODY {
        return Err(WitnessError::TooLarge);
    }
    Ok(body)
}

fn valid_id(id: &Value) -> bool {
    id.as_u64().is_some_and(|n| n > 0)
        || id.as_str().is_some_and(|s| {
            !s.is_empty()
                && s.len() <= 20
                && s.bytes().all(|b| b.is_ascii_digit())
                && s.parse::<u64>().is_ok_and(|n| n > 0)
        })
}

fn result_count(body: &[u8]) -> Result<usize, WitnessError> {
    if body.len() > MAX_BODY {
        return Err(WitnessError::TooLarge);
    }
    let doc: Value = serde_json::from_slice(body).map_err(|_| WitnessError::InvalidJson)?;
    let rows = doc
        .get("result")
        .and_then(|v| v.get("tracks"))
        .and_then(|v| v.get("results"))
        .and_then(Value::as_array)
        .ok_or(WitnessError::SchemaMismatch)?;
    if rows.is_empty() {
        return Err(WitnessError::Empty);
    }
    if rows.len() > MAX_RESULTS
        || rows.iter().any(|row| {
            !row.get("id").is_some_and(valid_id)
                || !row.get("title").and_then(Value::as_str).is_some_and(|s| {
                    !s.trim().is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control)
                })
        })
    {
        return Err(WitnessError::SchemaMismatch);
    }
    Ok(rows.len())
}

fn probe() -> Result<usize, WitnessError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .redirects(0)
        .user_agent("Akula catalog compatibility witness (anonymous)")
        .build();
    let response = match agent.get(ENDPOINT).set("Accept", "application/json").call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => {
            status(code)?;
            return Err(WitnessError::UnexpectedHttp(code));
        }
        Err(ureq::Error::Transport(_)) => return Err(WitnessError::Network),
    };
    status(response.status())?;
    result_count(&bounded_body(response.into_reader())?)
}

#[test]
fn public_catalog_shape_and_bounds() {
    let sample = br#"{"result":{"tracks":{"results":[{"id":"123","title":"Fixture"},{"id":456,"title":"Other","futureField":true}]}}}"#;
    assert_eq!(result_count(sample), Ok(2));
    assert_eq!(result_count(b"<!doctype html>"), Err(WitnessError::InvalidJson));
    assert_eq!(result_count(br#"{"error":{"name":"forbidden"}}"#), Err(WitnessError::SchemaMismatch));
    assert_eq!(result_count(br#"{"result":{"tracks":{"results":[]}}}"#), Err(WitnessError::Empty));
    for id in ["0", "-1", "null", "true", "\"bad\"", "\"18446744073709551616\""] {
        let value = format!(r#"{{"result":{{"tracks":{{"results":[{{"id":{id},"title":"Fixture"}}]}}}}}}"#);
        assert_eq!(result_count(value.as_bytes()), Err(WitnessError::SchemaMismatch));
    }
    assert_eq!(bounded_body(&vec![0; MAX_BODY + 1][..]), Err(WitnessError::TooLarge));
    assert_eq!(bounded_body(&[1, 2][..]), Ok(vec![1, 2]));
    assert_eq!(result_count(&vec![b' '; MAX_BODY + 1]), Err(WitnessError::TooLarge));
    assert_eq!(status(401), Err(WitnessError::AccessDenied));
    assert_eq!(status(403), Err(WitnessError::AccessDenied));
    assert_eq!(status(429), Err(WitnessError::RateLimited));
    assert_eq!(status(302), Err(WitnessError::UnexpectedHttp(302)));
    assert_eq!(status(503), Err(WitnessError::UnexpectedHttp(503)));
}

/// Run manually only after reviewing the provider's rules. Successful access
/// proves this request worked at that moment, not a supported provider API.
#[test]
#[ignore = "explicit anonymous catalog network witness; never run in normal CI"]
fn live_anonymous_catalog_probe() {
    let count = probe().expect("anonymous catalog witness did not establish access");
    println!("anonymous_catalog_valid_track_rows={count}");
}
