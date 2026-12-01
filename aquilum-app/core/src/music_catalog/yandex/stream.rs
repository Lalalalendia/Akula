//! Raw audio resolution, following the donor's get-file-info method.
//! No copied keys, DRM processing, preview promotion or alternate-client fallback.
use super::{Client, Error, Session, transport::status};
use ring::hmac;
use serde::Deserialize;
use std::{io::{Read,Write}, sync::atomic::{AtomicBool,Ordering},
    time::{SystemTime,UNIX_EPOCH}};
use zeroize::Zeroizing;

pub const MAX_AUDIO_BYTES: u64 = 64 * 1024 * 1024;

/// A provider-returned, already signed URL. No Debug/Serialize; no bearer is
/// sent to the CDN. Only an authorized resolver can construct this value.
pub struct AudioStream { url: Zeroizing<String> }

#[derive(Deserialize)]
struct DownloadEnvelope { result: DownloadResult }
#[derive(Deserialize)]
struct DownloadResult { #[serde(rename="downloadInfo")] info: DownloadInfo }
#[derive(Deserialize)]
struct DownloadInfo {
    codec: String,
    url: Option<String>,
    #[serde(default)] urls: Vec<String>,
    transport: Option<String>,
    #[serde(default)] preview: bool,
}

// Fixed HTTPS Yandex CDN names only. Reject userinfo, alternate ports,
// fragments, percent-encoded hostnames, backslashes and control characters.
fn cdn_url(s:&str)->bool {
    if s.len()>8192 || s.chars().any(|c|c.is_control()||c.is_whitespace()||matches!(c,'\\'|'#')) {
        return false;
    }
    let Some(rest)=s.strip_prefix("https://") else{return false;};
    let Some((host,_))=rest.split_once('/') else{return false;};
    if host.is_empty() || !host.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-')) {
        return false;
    }
    let host=host.to_ascii_lowercase();
    host.split('.').all(|label|!label.is_empty()&&!label.starts_with('-')&&!label.ends_with('-')) &&
        ["yandex.ru","yandex.net"].iter().any(|root|host==*root||host.ends_with(&format!(".{root}")))
}

fn parse_stream(body:&[u8])->Result<AudioStream,Error>{
    let raw:DownloadEnvelope=serde_json::from_slice(body).map_err(|_|Error::InvalidResponse)?;
    let info=raw.result.info;
    if !info.codec.eq_ignore_ascii_case("mp3") || info.preview ||
        info.transport.as_deref().is_some_and(|t|t!="raw") || info.urls.len()>8 {
        return Err(Error::StreamUnavailable);
    }
    let url=Zeroizing::new(info.url.or_else(||info.urls.into_iter().next()).ok_or(Error::StreamUnavailable)?);
    if !cdn_url(&url){return Err(Error::InvalidResponse);}
    Ok(AudioStream{url})
}

fn signature(key:&str, text:&str)->Zeroizing<String>{
    let tag=hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256,key.as_bytes()),text.as_bytes());
    let mut out=Zeroizing::new(String::with_capacity(43));
    const BASE64:&[u8;64]=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for group in tag.as_ref().chunks(3){
        let a=group[0];let b=group.get(1).copied().unwrap_or(0);let c=group.get(2).copied().unwrap_or(0);
        out.push(BASE64[(a>>2) as usize] as char);
        out.push(BASE64[(((a&3)<<4)|(b>>4)) as usize] as char);
        if group.len()>1{out.push(BASE64[(((b&15)<<2)|(c>>6)) as usize] as char);}
        if group.len()>2{out.push(BASE64[(c&63) as usize] as char);}
    }
    out
}

impl Client {
    /// Request a raw MP3 using the signing material authorized for this
    /// integration. The server decides availability; no access-denial retry.
    pub fn resolve_audio(&self, session:&Session, track_id:&str)->Result<AudioStream,Error>{
        self.check(session)?;
        let id=super::super::id(&serde_json::Value::String(track_id.to_owned()),false)
            .map_err(|_|Error::InvalidTrack)?;
        let key=self.credentials.stream_signing_key.as_ref().ok_or(Error::StreamUnavailable)?;
        let ts=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|Error::InvalidConfiguration)?
            .as_secs().to_string();
        let quality="nq";let codec="mp3";let transport="raw";
        let sign=signature(key,&format!("{ts}{id}{quality}{codec}{transport}"));
        let body=self.get(session,"/get-file-info",&[
            ("ts",&ts),("trackId",&id),("quality",quality),("codecs",codec),
            ("transports",transport),("sign",sign.as_str())])?;
        parse_stream(&body)
    }

    /// Bounded transfer into the caller's private playback cache. The caller
    /// discards incomplete data; no library export, auth header or redirects.
    pub fn transfer_audio(&self, stream:&AudioStream, output:&mut impl Write, stop:&AtomicBool)
        ->Result<u64,Error>
    {
        if stop.load(Ordering::Acquire){return Err(Error::Cancelled);}
        let response=match self.http.get(stream.url.as_str()).call(){
            Ok(r) if r.status()==200=>r,
            Ok(r)=>return Err(status(r.status())),
            Err(ureq::Error::Status(code,_))=>return Err(status(code)),
            Err(ureq::Error::Transport(_))=>return Err(Error::Network),
        };
        let expected=response.header("Content-Length").map(|v|v.parse::<u64>()).transpose()
            .map_err(|_|Error::InvalidResponse)?;
        if expected.is_some_and(|n|n==0||n>MAX_AUDIO_BYTES){return Err(Error::ResponseTooLarge);}
        if !response.header("Content-Type").is_some_and(|v| {
            let mime=v.split(';').next().unwrap_or("").trim();
            mime.eq_ignore_ascii_case("audio/mpeg")||mime.eq_ignore_ascii_case("audio/mp3")||
            mime.eq_ignore_ascii_case("application/octet-stream")
        }){return Err(Error::InvalidResponse);}
        copy_audio(response.into_reader(),output,stop,expected)
    }
}

fn copy_audio(mut input:impl Read,output:&mut impl Write,stop:&AtomicBool,expected:Option<u64>)->Result<u64,Error>{
    let mut buffer=[0;64*1024];let mut total=0u64;
    loop{
        if stop.load(Ordering::Acquire){return Err(Error::Cancelled);}
        let n=input.read(&mut buffer).map_err(|_|Error::Network)?;
        if n==0{break;}
        total=total.checked_add(n as u64).ok_or(Error::ResponseTooLarge)?;
        if total>MAX_AUDIO_BYTES||expected.is_some_and(|e|total>e){return Err(Error::ResponseTooLarge);}
        if stop.load(Ordering::Acquire){return Err(Error::Cancelled);}
        output.write_all(&buffer[..n]).map_err(|_|Error::Io)?;
    }
    if stop.load(Ordering::Acquire){return Err(Error::Cancelled);}
    if total==0||expected.is_some_and(|n|n!=total){return Err(Error::InvalidResponse);}
    output.flush().map_err(|_|Error::Io)?;Ok(total)
}

#[cfg(test)] mod tests;
