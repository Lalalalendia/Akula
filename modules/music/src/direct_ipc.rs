//! Bounded direct playback protocol over the admitted helper's private stdio.
//! The host supplies only one local, already authorized audio file, never a URL or token.
use std::io::{self, Read, Write};
pub const MAGIC: [u8; 4] = *b"AKD1";
pub const MAX_PATH: usize = 2048;
pub const STATUS_BYTES: usize = 24;
pub const MAX_DURATION: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source { pub path: String, pub duration_ms: u64 }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command { Status, Pause, Resume, Stop, Seek(u64) }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Phase { Loading, Playing, Paused, Ended, Stopped, Failed }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Status {
    pub phase: Phase, pub accepted: bool, pub pending: bool, pub joined: bool,
    pub position_ms: u64, pub listened_ms: u64,
}
impl Status {
    pub fn terminal(self) -> bool { matches!(self.phase, Phase::Ended | Phase::Stopped | Phase::Failed) }
}
fn invalid() -> io::Error { io::Error::new(io::ErrorKind::InvalidData, "invalid direct music IPC") }
fn valid(s: &Source) -> bool {
    !s.path.is_empty() && s.path.len() <= MAX_PATH && !s.path.chars().any(char::is_control)
        && (1..=MAX_DURATION).contains(&s.duration_ms)
}
pub fn write_source(out: &mut impl Write, source: &Source) -> io::Result<()> {
    if !valid(source) { return Err(invalid()); }
    out.write_all(&MAGIC)?;
    out.write_all(&(source.path.len() as u16).to_le_bytes())?;
    out.write_all(&source.duration_ms.to_le_bytes())?;
    out.write_all(source.path.as_bytes())?;
    out.flush()
}
/// The routing owner has already consumed and matched MAGIC.
pub fn read_source(input: &mut impl Read) -> io::Result<Source> {
    let mut header = [0; 10];
    input.read_exact(&mut header)?;
    let len = u16::from_le_bytes(header[..2].try_into().unwrap()) as usize;
    if len == 0 || len > MAX_PATH { return Err(invalid()); }
    let duration_ms = u64::from_le_bytes(header[2..].try_into().unwrap());
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes)?;
    let path = String::from_utf8(bytes).map_err(|_| invalid())?;
    let source = Source { path, duration_ms };
    if !valid(&source) { return Err(invalid()); }
    Ok(source)
}
pub fn write_command(out: &mut impl Write, command: Command) -> io::Result<()> {
    let code = match command { Command::Status=>0,Command::Pause=>1,Command::Resume=>2,Command::Stop=>3,Command::Seek(_)=>4 };
    out.write_all(&[code])?;
    if let Command::Seek(ms)=command { out.write_all(&ms.to_le_bytes())?; }
    out.flush()
}
pub fn read_command(input: &mut impl Read) -> io::Result<Option<Command>> {
    let mut code = [0];
    match input.read_exact(&mut code) {
        Ok(()) => {}, Err(e) if e.kind()==io::ErrorKind::UnexpectedEof=>return Ok(None), Err(e)=>return Err(e),
    }
    Ok(Some(match code[0] {
        0=>Command::Status,1=>Command::Pause,2=>Command::Resume,3=>Command::Stop,
        4=>{let mut ms=[0;8];input.read_exact(&mut ms)?;Command::Seek(u64::from_le_bytes(ms))},
        _=>return Err(invalid()),
    }))
}
pub fn write_status(out: &mut impl Write, s: Status) -> io::Result<()> {
    let mut bytes=[0; STATUS_BYTES];bytes[..4].copy_from_slice(&MAGIC);
    bytes[4]=s.phase as u8;bytes[5]=u8::from(s.accepted);bytes[6]=u8::from(s.pending);bytes[7]=u8::from(s.joined);
    bytes[8..16].copy_from_slice(&s.position_ms.to_le_bytes());bytes[16..].copy_from_slice(&s.listened_ms.to_le_bytes());
    out.write_all(&bytes)?;out.flush()
}
pub fn decode_status(bytes: [u8;STATUS_BYTES]) -> io::Result<Status> {
    if bytes[..4]!=MAGIC || bytes[5..8].iter().any(|b|*b>1) {return Err(invalid());}
    let phase=match bytes[4]{0=>Phase::Loading,1=>Phase::Playing,2=>Phase::Paused,3=>Phase::Ended,4=>Phase::Stopped,5=>Phase::Failed,_=>return Err(invalid())};
    let status=Status{phase,accepted:bytes[5]!=0,pending:bytes[6]!=0,joined:bytes[7]!=0,
        position_ms:u64::from_le_bytes(bytes[8..16].try_into().unwrap()),listened_ms:u64::from_le_bytes(bytes[16..].try_into().unwrap())};
    if status.joined && (!status.terminal() || status.pending) || status.position_ms>MAX_DURATION {return Err(invalid());}
    Ok(status)
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn roundtrip_and_bounds(){
        let src=Source{path:"C:\\Music\\fixture.mp3".into(),duration_ms:1000};
        let mut bytes=Vec::new();write_source(&mut bytes,&src).unwrap();assert_eq!(&bytes[..4],&MAGIC);
        assert_eq!(read_source(&mut &bytes[4..]).unwrap(),src);
        assert!(write_source(&mut Vec::new(),&Source{duration_ms:0,..src}).is_err());
        assert!(read_source(&mut &[255,255,0,0,0,0,0,0,0,0][..]).is_err());
        let mut bytes=Vec::new();write_command(&mut bytes,Command::Seek(999)).unwrap();
        assert_eq!(read_command(&mut bytes.as_slice()).unwrap(),Some(Command::Seek(999)));
        assert!(read_command(&mut &[4,1][..]).is_err());
    }
    #[test] fn status_rejects_false_cleanup(){
        let s=Status{phase:Phase::Playing,accepted:true,pending:false,joined:false,position_ms:100,listened_ms:100};
        let mut b=Vec::new();write_status(&mut b,s).unwrap();assert_eq!(decode_status(b.clone().try_into().unwrap()).unwrap(),s);
        b[7]=1;assert!(decode_status(b.try_into().unwrap()).is_err());
    }
}
