use super::*;

#[test]
fn device_attempt_has_server_interval_and_expiry() {
    let now=Instant::now();
    let raw=br#"{"device_code":"test-device","user_code":"AB12","verification_url":"https://oauth.yandex.ru/device","interval":5,"expires_in":300}"#;
    let login=codes(raw,"fixture",now).unwrap();
    assert_eq!(login.user_code(),"AB12");
    assert_eq!(login.check("fixture",now),Ok(false));
    assert_eq!(login.check("fixture",now+Duration::from_secs(5)),Ok(true));
    assert_eq!(login.check("other",now),Err(Error::WrongClient));
    assert_eq!(login.check("fixture",now+Duration::from_secs(300)),Err(Error::LoginExpired));
    let bad=br#"{"device_code":"test-device","user_code":"AB12","verification_url":"https://example.org/device","interval":5,"expires_in":300}"#;
    assert!(matches!(codes(bad,"fixture",now),Err(Error::InvalidResponse)));
}

#[test]
fn token_response_requires_expected_music_grants_when_explicit() {
    let good=br#"{"token_type":"bearer","access_token":"fixture","refresh_token":"refresh","expires_in":3600,"scope":"music:content music:read"}"#;
    let session=tokens(good,"fixture").unwrap();
    assert!(session.can_refresh());
    assert_eq!(session.client_id,"fixture");
    let wrong=br#"{"token_type":"bearer","access_token":"fixture","expires_in":3600,"scope":"login:info"}"#;
    assert!(matches!(tokens(wrong,"fixture"),Err(Error::AccessDenied)));
    let bad=br#"{"token_type":"bearer","access_token":"x\ny","expires_in":3600}"#;
    assert!(matches!(tokens(bad,"fixture"),Err(Error::InvalidResponse)));
    assert_eq!(rejected(br#"{"error":"invalid_scope"}"#,400),Error::AccessDenied);
}
