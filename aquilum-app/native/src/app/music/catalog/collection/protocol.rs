//! Fixed, bounded UIA request/reply; never execute labels or provider data.
use serde::{Deserialize,Serialize};
use std::collections::HashSet;

pub(super) const MAX_REPLY:usize=256*1024;
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="PascalCase")]
pub(super) struct Window {
    id:u32, hwnd:String, start:String, path:String,
    pub(super) title:String, pub(super) signer:String,
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(rename_all="PascalCase")]
pub(super) struct Control {
    runtime:String, pub(super) name:String, automation_id:String,
    role:String, pub(super) pattern:String, pub(super) state:String,
}
#[derive(Debug,Serialize)]
#[serde(tag="kind",rename_all="snake_case")]
pub(super) enum Request {Scan,#[cfg(test)] Probe,Act{window:Window,control:Control}}
#[derive(Debug,Deserialize)]
#[serde(tag="kind",rename_all="snake_case")]
pub(super) enum Reply {Scan{window:Window,controls:Vec<Control>},Sent,Error{code:String}}

fn text(s:&str,limit:usize,empty:bool)->bool {
    s.len()<=limit && (empty || !s.trim().is_empty())
        && !s.chars().any(|c|c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn valid_window(w:&Window)->bool {
    w.id>0 && w.hwnd.parse::<i64>().is_ok_and(|v|v!=0)
        && w.start.parse::<i64>().is_ok_and(|v|v>0)
        && text(&w.path,8192,false) && text(&w.title,960,false) && text(&w.signer,960,false)
}
fn valid_control(c:&Control)->bool {
    let count=c.runtime.split(',').count();
    count<=64 && c.runtime.len()<=768 && c.runtime.split(',').all(|v|v.parse::<i32>().is_ok())
        && text(&c.name,960,false) && text(&c.automation_id,960,true)
        && matches!(c.role.as_str(),"ControlType.Button"|"ControlType.CheckBox"|"ControlType.RadioButton"|
            "ControlType.MenuItem"|"ControlType.TabItem"|"ControlType.Hyperlink"|"ControlType.ListItem")
        && matches!((c.pattern.as_str(),c.state.as_str()),("Toggle","On"|"Off")|
            ("ExpandCollapse","Expanded"|"Collapsed")|("Select","False")|("Invoke",""))
}
pub(super) fn decode(bytes:&[u8])->Result<Reply,()> {
    if bytes.len()>MAX_REPLY{return Err(());}
    let reply:Reply=serde_json::from_slice(bytes).map_err(|_|())?;
    if let Reply::Scan{window,controls}=&reply {
        let mut unique=HashSet::new();
        if !valid_window(window) || controls.len()>200 ||
            controls.iter().any(|c|!valid_control(c)||!unique.insert(&c.runtime)){return Err(());}
    }
    Ok(reply)
}

pub(super) fn script(request:&Request)->Result<String,()> {
    let json=serde_json::to_string(request).map_err(|_|())?;
    // Only the embedded fixed script is code. Encode non-ASCII JSON UTF-16
    // units and double apostrophes inside one PowerShell single-quoted string.
    use std::fmt::Write;
    let mut ascii=String::new();
    for unit in json.encode_utf16(){
        if unit==39 {ascii.push_str("''");}
        else if unit<=127 {ascii.push(char::from(unit as u8));}
        else {write!(&mut ascii,"\\u{unit:04X}").map_err(|_|())?;}
    }
    let body=include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/../../modules/music/wasapi-lab/scripts/yandex-ui-controls.ps1"));
    if !body.is_ascii() || ascii.len()>64*1024{return Err(());}
    Ok(format!("& {{\n{body}\n}} -BridgeJson '{ascii}'\n"))
}

#[cfg(test)]
pub(super) fn contract() {
    let sample=br#"{"kind":"scan","window":{"Id":1,"Hwnd":"2","Start":"3","Path":"C:/music.exe","Title":"Track","Signer":"CN=Yandex"},"controls":[{"Runtime":"42,1","Name":"Like","AutomationId":"a","Role":"ControlType.Button","Pattern":"Toggle","State":"Off"}]}"#;
    let Reply::Scan{window,mut controls}=decode(sample).unwrap() else{panic!()};
    let mut c=controls.remove(0);c.name="O'Brien \u{1f3b5}".into();
    let command=script(&Request::Act{window,control:c}).unwrap();
    assert!(command.contains("O''Brien \\uD83C\\uDFB5"));
    assert!(command.is_ascii());
    assert!(decode(&vec![0;MAX_REPLY+1]).is_err());
    assert!(decode(br#"{"kind":"scan","window":{},"controls":[]}"#).is_err());
    assert!(decode(br#"{"kind":"sent"}"#).is_ok());
}
