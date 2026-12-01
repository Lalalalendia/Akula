use super::*;

pub(super) fn track(v: &Value) -> Parsed<Track> {
    let album = optional(v.get("albums"), |a| {
        let albums = a.as_array().ok_or(CatalogError::Schema)?;
        if albums.len() > MAX_ROWS { return Err(CatalogError::Schema); }
        albums.first().map(|album| named(album, "title")).transpose()
    })?.flatten();
    let duration_ms = optional(v.get("durationMs"), number)?;
    if duration_ms.is_some_and(|n| n > i64::MAX as u64) { return Err(CatalogError::Schema); }
    let available = optional(v.get("available"), |v| v.as_bool().ok_or(CatalogError::Schema))?;
    Ok(Track {
        id: required_id(v.get("id"), false)?,
        title: title(v.get("title"))?,
        version: optional(v.get("version"), text)?,
        artists: artists(v)?,
        album,
        duration_ms: duration_ms.filter(|n| *n > 0),
        available,
        // A cover is opaque display metadata; it never becomes a request here.
        cover_template: optional(v.get("coverUri"), text)?,
    })
}

pub(super) fn artist(v: &Value) -> Parsed<Artist> {
    Ok(Artist {
        identity: named(v, "name")?,
        cover_template: optional(v.pointer("/cover/uri").or_else(|| v.get("ogImage")), text)?,
    })
}

pub(super) fn album(v: &Value) -> Parsed<Album> {
    let year = optional(v.get("year"), |year| {
        u32::try_from(number(year)?).map_err(|_| CatalogError::Schema)
    })?;
    Ok(Album {
        identity: named(v, "title")?,
        artists: artists(v)?,
        year,
        cover_template: optional(v.get("coverUri").or_else(|| v.pointer("/cover/uri")), text)?,
    })
}

pub(super) fn playlist(v: &Value) -> Parsed<Playlist> {
    Ok(Playlist {
        owner_id: required_id(v.get("uid").or_else(|| v.pointer("/owner/uid")), false)?,
        kind: required_id(v.get("kind"), true)?,
        title: title(v.get("title"))?,
        owner: optional(v.pointer("/owner/name").or_else(|| v.pointer("/owner/login")), text)?,
        track_count: optional(v.get("trackCount"), number)?,
    })
}
