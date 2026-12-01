//! Provider search response metadata only. No account, HTTP or playback rights.
//! Data mapping informed by yamusic-rs 1.1.11, src/api.rs at 37a80265;
//! independently implemented with Akula's existing JSON dependency and bounds.
use serde_json::Value;
mod rows;
pub mod yandex;
#[cfg(test)] mod tests;

pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_ROWS: usize = 100;
const MAX_TEXT: usize = 4096;
const MAX_ARTISTS: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogError { TooLarge, InvalidJson, Schema }

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Named { pub id: String, pub name: String }

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub version: Option<String>,
    pub artists: Option<Vec<Named>>,
    pub album: Option<Named>,
    pub duration_ms: Option<u64>,
    /// Provider-reported availability, not verified playback authorization.
    pub available: Option<bool>,
    pub cover_template: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Artist { pub identity: Named, pub cover_template: Option<String> }

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Album {
    pub identity: Named,
    pub artists: Option<Vec<Named>>,
    pub year: Option<u32>,
    pub cover_template: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Playlist {
    pub owner_id: String,
    pub kind: String,
    pub title: String,
    pub owner: Option<String>,
    pub track_count: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Page<T> { pub rows: Vec<T>, pub total: Option<u64> }

/// Missing groups are not empty results. Provider response order is preserved.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SearchResults {
    pub tracks: Option<Page<Track>>,
    pub artists: Option<Page<Artist>>,
    pub albums: Option<Page<Album>>,
    pub playlists: Option<Page<Playlist>>,
}

type Parsed<T> = Result<T, CatalogError>;

pub fn parse_search(body: &[u8]) -> Parsed<SearchResults> {
    if body.len() > MAX_RESPONSE_BYTES { return Err(CatalogError::TooLarge); }
    let doc: Value = serde_json::from_slice(body).map_err(|_| CatalogError::InvalidJson)?;
    let result = doc.get("result").and_then(Value::as_object).ok_or(CatalogError::Schema)?;
    let page = SearchResults {
        tracks: group(result.get("tracks"), rows::track)?,
        artists: group(result.get("artists"), rows::artist)?,
        albums: group(result.get("albums"), rows::album)?,
        playlists: group(result.get("playlists"), rows::playlist)?,
    };
    if page.tracks.is_none() && page.artists.is_none()
        && page.albums.is_none() && page.playlists.is_none() {
        return Err(CatalogError::Schema);
    }
    Ok(page)
}

fn group<T>(value: Option<&Value>, parse: fn(&Value) -> Parsed<T>) -> Parsed<Option<Page<T>>> {
    let Some(value) = value else { return Ok(None); };
    let rows = value.get("results").and_then(Value::as_array).ok_or(CatalogError::Schema)?;
    if rows.len() > MAX_ROWS { return Err(CatalogError::Schema); }
    let total = optional(value.get("total"), number)?;
    if total.is_some_and(|n| n < rows.len() as u64) { return Err(CatalogError::Schema); }
    let rows = rows.iter().map(parse).collect::<Parsed<Vec<_>>>()?;
    Ok(Some(Page { rows, total }))
}

fn optional<T>(value: Option<&Value>, parse: impl FnOnce(&Value) -> Parsed<T>) -> Parsed<Option<T>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => parse(value).map(Some),
    }
}

fn number(value: &Value) -> Parsed<u64> {
    value.as_u64().ok_or(CatalogError::Schema)
}

/// IDs are canonical decimal strings. Do not retain arbitrary path or URL text.
fn id(value: &Value, allow_zero: bool) -> Parsed<String> {
    let n = match value {
        Value::Number(_) => number(value)?,
        Value::String(s) if !s.is_empty() && s.len() <= 20
            && s.bytes().all(|b| b.is_ascii_digit()) => s.parse().map_err(|_| CatalogError::Schema)?,
        _ => return Err(CatalogError::Schema),
    };
    if n == 0 && !allow_zero { return Err(CatalogError::Schema); }
    Ok(n.to_string())
}

fn required_id(value: Option<&Value>, allow_zero: bool) -> Parsed<String> {
    id(value.ok_or(CatalogError::Schema)?, allow_zero)
}

fn text(value: &Value) -> Parsed<String> {
    let s = value.as_str().ok_or(CatalogError::Schema)?;
    if s.len() > MAX_TEXT || s.chars().any(|c| c.is_control()
        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return Err(CatalogError::Schema);
    }
    Ok(s.to_owned())
}

fn title(value: Option<&Value>) -> Parsed<String> {
    let s = text(value.ok_or(CatalogError::Schema)?)?;
    if s.trim().is_empty() { return Err(CatalogError::Schema); }
    Ok(s)
}

fn named(value: &Value, name_key: &str) -> Parsed<Named> {
    Ok(Named { id: required_id(value.get("id"), false)?, name: title(value.get(name_key))? })
}

fn artists(value: &Value) -> Parsed<Option<Vec<Named>>> {
    optional(value.get("artists"), |v| {
        let list = v.as_array().ok_or(CatalogError::Schema)?;
        if list.len() > MAX_ARTISTS { return Err(CatalogError::Schema); }
        list.iter().map(|a| named(a, "name")).collect()
    })
}
