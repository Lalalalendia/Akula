use super::*;
use serde_json::json;

fn parse(value: Value) -> Parsed<SearchResults> {
    parse_search(&serde_json::to_vec(&value).unwrap())
}
fn track_page(rows: Vec<Value>) -> Value {
    json!({"result":{"tracks":{"results": rows}}})
}

#[test]
fn maps_all_four_search_categories_in_provider_order() {
    let page = parse(json!({"result":{
        "tracks":{"total":3,"results":[
            {"id":"00123","title":"Песня","version":"Live","durationMs":213_000,
             "artists":[{"id":7,"name":"Первый"},{"id":"8","name":"Второй"}],
             "albums":[{"id":19,"title":"Альбом"}],"available":true,"coverUri":"cover/%%"},
            {"id":124,"title":"Unavailable","available":false}
        ]},
        "artists":{"results":[{"id":7,"name":"Первый","cover":{"uri":"artist/%%"}}]},
        "albums":{"results":[{"id":"19","title":"Альбом","year":2024,
           "artists":[{"id":7,"name":"Первый"}],"coverUri":"album/%%"}]},
        "playlists":{"results":[{"kind":3,"owner":{"uid":99,"login":"listener"},
           "title":"Collection","trackCount":12}]}
    }})).unwrap();
    let tracks = page.tracks.unwrap();
    assert_eq!(tracks.total, Some(3));
    let t = &tracks.rows[0];
    assert_eq!((&*t.id, &*t.title, t.version.as_deref()), ("123", "Песня", Some("Live")));
    assert_eq!(t.duration_ms, Some(213_000));
    assert_eq!(t.artists.as_ref().unwrap()[1].name, "Второй");
    assert_eq!(t.album.as_ref().unwrap().id, "19");
    assert_eq!(t.cover_template.as_deref(), Some("cover/%%"));
    assert_eq!(t.available, Some(true));
    assert_eq!(tracks.rows[1].available, Some(false));
    assert_eq!(page.artists.unwrap().rows[0].identity.id, "7");
    assert_eq!(page.albums.unwrap().rows[0].year, Some(2024));
    let playlist = &page.playlists.unwrap().rows[0];
    assert_eq!((&*playlist.owner_id, &*playlist.kind), ("99","3"));
    assert_eq!(playlist.owner.as_deref(), Some("listener"));
    assert_eq!(playlist.track_count, Some(12));
}

#[test]
fn empty_missing_and_unknown_metadata_are_distinct() {
    let p = parse(track_page(vec![])).unwrap();
    assert!(p.tracks.unwrap().rows.is_empty());
    assert!(p.artists.is_none());
    let p = parse(track_page(vec![json!({"id":1,"title":"Unknown","durationMs":0})])).unwrap();
    let t = &p.tracks.unwrap().rows[0];
    assert_eq!(t.available, None);
    assert_eq!(t.duration_ms, None);
    assert_eq!(t.artists, None);
    assert_eq!(t.album, None);
}

#[test]
fn rejects_bad_envelopes_counts_and_hostile_metadata() {
    for value in [
        json!({"error":{"name":"forbidden"}}),
        json!({"result":{}}),
        json!({"result":{"tracks":null}}),
        json!({"result":{"tracks":{"total":0,"results":[{"id":1,"title":"a"}]}}}),
        track_page(vec![json!({"id":"https://host/1","title":"a"})]),
        track_page(vec![json!({"id":1,"title":" "})]),
        track_page(vec![json!({"id":1,"title":"bad\u{202e}"})]),
        track_page(vec![json!({"id":1,"title":"a","available":"true"})]),
        track_page(vec![json!({"id":1,"title":"a","durationMs":-1})]),
        track_page(vec![json!({"id":1,"title":"a","artists":{}})]),
    ] {
        assert_eq!(parse(value), Err(CatalogError::Schema));
    }
}

#[test]
fn enforces_response_group_and_artist_bounds() {
    assert_eq!(parse_search(&vec![0; MAX_RESPONSE_BYTES + 1]), Err(CatalogError::TooLarge));
    assert_eq!(parse_search(b"<html>"), Err(CatalogError::InvalidJson));
    let row = json!({"id":1,"title":"a"});
    assert_eq!(parse(track_page(vec![row; MAX_ROWS + 1])), Err(CatalogError::Schema));
    let row = json!({"id":1,"title":"a","artists":vec![json!({"id":2,"name":"a"}); MAX_ARTISTS + 1]});
    assert_eq!(parse(track_page(vec![row])), Err(CatalogError::Schema));
}
