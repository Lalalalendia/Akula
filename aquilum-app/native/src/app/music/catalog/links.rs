//! Validate only known official share-link shapes; discard query and fragment.
const ORIGIN: &str = "https://music.yandex.ru/";
const MAX_LINK: usize = 2048;

fn number(s: &str) -> bool {
    !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit())
        && s.parse::<u64>().is_ok_and(|n| n > 0)
}
fn uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i,b)| {
        if matches!(i,8|13|18|23) { b == b'-' } else { b.is_ascii_hexdigit() }
    })
}
fn playlist(s: &str) -> bool {
    uuid(s) || ["lk.","ik.","ar."].iter().any(|prefix| s.strip_prefix(*prefix).is_some_and(uuid))
}
fn login(s: &str) -> bool {
    !s.is_empty() && s.len() <= 80 && s != "." && s != ".."
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'.'|b'_'|b'-'))
}

pub(super) fn clean(raw: &str) -> Option<String> {
    if raw.len() > MAX_LINK || raw.chars().any(|c| c.is_control() ||
        matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) { return None; }
    let rest = raw.trim().strip_prefix(ORIGIN)?;
    let path = rest.split(['?','#']).next()?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let allowed = match path.split('/').collect::<Vec<_>>().as_slice() {
        ["track",id] | ["album",id] | ["artist",id] => number(id),
        ["album",album,"track",track] => number(album) && number(track),
        ["playlists",id] => playlist(id),
        ["users",user,"playlists",id] => login(user) && number(id),
        ["home"] => true,
        _ => false,
    };
    allowed.then(|| format!("{ORIGIN}{path}"))
}

#[cfg(test)]
pub(super) fn contract() {
    let valid = [
        ("track/123?utm_source=web#ignored","track/123"),
        ("album/42/track/123/","album/42/track/123"),
        ("album/42","album/42"),
        ("artist/7","artist/7"),
        ("users/a.b_c-1/playlists/3","users/a.b_c-1/playlists/3"),
        ("playlists/51ab7bfa-77b0-c3ef-882d-7ae693ed6959","playlists/51ab7bfa-77b0-c3ef-882d-7ae693ed6959"),
        ("playlists/lk.b083603e-4960-4edb-8640-a82c1f9712dc?token=discard","playlists/lk.b083603e-4960-4edb-8640-a82c1f9712dc"),
        ("home","home"),
    ];
    for (input,expected) in valid {
        assert_eq!(clean(&format!("{ORIGIN}{input}")),Some(format!("{ORIGIN}{expected}")));
    }
    for input in [
        "http://music.yandex.ru/track/1",
        "https://music.yandex.ru.evil.example/track/1",
        "https://music.yandex.ru@evil.example/track/1",
        "https://music.yandex.ru:443/track/1",
        "https://music.yandex.ru//evil.example/track/1",
        "https://music.yandex.ru/track/0",
        "https://music.yandex.ru/track/18446744073709551616",
        "https://music.yandex.ru/track/1%2f..",
        "https://music.yandex.ru/users/../playlists/3",
        "https://music.yandex.ru/album/1/track/2/extra",
        "https://music.yandex.ru/playlists/bad",
        "https://music.yandex.ru/track/1\n",
        "https://music.yandex.ru/track/1?\u{202e}",
        "javascript:alert(1)",
    ] { assert!(clean(input).is_none(),"{input}"); }
    assert!(clean(&format!("{ORIGIN}track/1?{}","x".repeat(MAX_LINK))).is_none());
}
