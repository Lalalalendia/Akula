use super::*;
#[test]
fn provider_url_and_raw_mp3_only(){
    for s in ["https://cdn.yandex.net/audio?signature=fixture","https://a.yandex.ru/path"]{assert!(cdn_url(s));}
    for s in ["http://cdn.yandex.net/a","https://cdn.yandex.net.evil.org/a","https://cdn.yandex.net@evil.org/a",
        "https://evil.org/a","https://cdn.yandex.net:444/a","https://cdn.yandex.net\\evil.org/a","https://cdn.yandex.net/a#x"]{
        assert!(!cdn_url(s),"{s}");
    }
    let raw=br#"{"result":{"downloadInfo":{"codec":"mp3","transport":"raw","url":"https://cdn.yandex.net/audio?signature=fixture"}}}"#;
    assert!(parse_stream(raw).is_ok());
    let encrypted=br#"{"result":{"downloadInfo":{"codec":"mp3","transport":"encrypted","url":"https://cdn.yandex.net/a"}}}"#;
    assert!(matches!(parse_stream(encrypted),Err(Error::StreamUnavailable)));
    let preview=br#"{"result":{"downloadInfo":{"codec":"mp3","preview":true,"url":"https://cdn.yandex.net/a"}}}"#;
    assert!(matches!(parse_stream(preview),Err(Error::StreamUnavailable)));
}

#[test]
fn hmac_standard_base64_without_padding(){
    // RFC 4231 case 1 with a fixture key; no service credentials.
    let key="\u{000b}".repeat(20);
    assert_eq!(signature(&key,"Hi There").as_str(),"sDRMYdjbOFNcqK/OrwvxK4gdwgDJgz2nJuk3bC4yz/c");
}

#[test]
fn transfer_rejects_short_oversized_and_cancelled_data(){
    let stop=AtomicBool::new(false);let mut out=Vec::new();
    assert_eq!(copy_audio(&b"abc"[..],&mut out,&stop,Some(3)),Ok(3));
    assert_eq!(out,b"abc");
    assert_eq!(copy_audio(&b"a"[..],&mut Vec::new(),&stop,Some(2)),Err(Error::InvalidResponse));
    assert_eq!(copy_audio(&b"abc"[..],&mut Vec::new(),&stop,Some(2)),Err(Error::ResponseTooLarge));
    stop.store(true,Ordering::Release);
    assert_eq!(copy_audio(&b"a"[..],&mut Vec::new(),&stop,None),Err(Error::Cancelled));
}
