//! Version 1 of the private, bounded host/helper pipe protocol.
//! No OS imports, sockets, paths, credentials, or playback history.
mod fields;
mod frame;
pub use frame::MAX_PAYLOAD;
use super::{Control, MediaStatus, ProbeError};
use fields::Decoder;
use frame::{invalid, read_frame, write_frame};
use std::io::{self, Read, Write};

const REQUEST: u8 = 1;
const REPLY: u8 = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    List,
    Select { listing: u64, index: u8 },
    Status { selection: u64 },
    Control { selection: u64, command: Control },
    Clear { selection: u64 },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Request { pub id: u64, pub command: Command }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault { Contract(ProbeError), Native, Stale }

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Response {
    Listed(Vec<String>),
    Selected(MediaStatus),
    Status(MediaStatus),
    Accepted(bool),
    Cleared,
    Error(Fault),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reply { pub id: u64, pub response: Response }

// The service must additionally require strictly increasing request IDs,
// revision-scoped selection, one outstanding request and exact reply match.
// Successful List/Select uses that request ID as its revision. No retry.
pub fn write_request(writer: &mut impl Write, request: &Request) -> io::Result<()> {
    let mut body = Vec::new();
    match request.command {
        Command::List => body.push(0),
        Command::Select { listing, index } => { body.push(1); fields::id(&mut body, listing)?; body.push(index); }
        Command::Status { selection } => { body.push(2); fields::id(&mut body, selection)?; }
        Command::Control { selection, command } => {
            body.push(3); fields::id(&mut body, selection)?; fields::control(&mut body, command);
        }
        Command::Clear { selection } => { body.push(4); fields::id(&mut body, selection)?; }
    }
    write_frame(writer, REQUEST, request.id, &body)
}

pub fn read_request(reader: &mut impl Read) -> io::Result<Option<Request>> {
    let Some((id, body)) = read_frame(reader, REQUEST)? else { return Ok(None); };
    let mut r = Decoder(&body);
    let command = match r.byte()? {
        0 => Command::List,
        1 => Command::Select { listing: r.id()?, index: r.byte()? },
        2 => Command::Status { selection: r.id()? },
        3 => Command::Control { selection: r.id()?, command: r.control()? },
        4 => Command::Clear { selection: r.id()? },
        _ => return Err(invalid("unknown music IPC command")),
    };
    r.finish()?;
    Ok(Some(Request { id, command }))
}

pub fn write_reply(writer: &mut impl Write, reply: &Reply) -> io::Result<()> {
    let mut body = Vec::new();
    match &reply.response {
        Response::Listed(names) => { body.push(0); fields::names(&mut body, names)?; }
        Response::Selected(status) => { body.push(1); fields::status(&mut body, status)?; }
        Response::Status(status) => { body.push(2); fields::status(&mut body, status)?; }
        Response::Accepted(value) => { body.push(3); body.push(u8::from(*value)); }
        Response::Cleared => body.push(4),
        Response::Error(Fault::Contract(error)) => { body.push(5); fields::error(&mut body, *error); }
        Response::Error(Fault::Native) => body.push(6),
        Response::Error(Fault::Stale) => body.push(7),
    }
    write_frame(writer, REPLY, reply.id, &body)
}

pub fn read_reply(reader: &mut impl Read) -> io::Result<Option<Reply>> {
    let Some((id, body)) = read_frame(reader, REPLY)? else { return Ok(None); };
    let mut r = Decoder(&body);
    let response = match r.byte()? {
        0 => Response::Listed(r.names()?),
        1 => Response::Selected(r.status()?),
        2 => Response::Status(r.status()?),
        3 => Response::Accepted(r.boolean()?),
        4 => Response::Cleared,
        5 => Response::Error(Fault::Contract(r.error()?)),
        6 => Response::Error(Fault::Native),
        7 => Response::Error(Fault::Stale),
        _ => return Err(invalid("unknown music IPC response")),
    };
    r.finish()?;
    Ok(Some(Reply { id, response }))
}
