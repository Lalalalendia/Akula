use super::{Command, Request, REQUEST, fields::{self, Decoder}, frame::{invalid, read_frame, write_frame}};
use std::io::{self, Read, Write};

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
        Command::Confirm { selection } => { body.push(5); fields::id(&mut body, selection)?; }
        Command::Hello => body.push(6), Command::Mixer(command)=>{body.push(7);fields::write_mixer_command(&mut body,command)?;}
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
        5 => Command::Confirm { selection: r.id()? },
        6 => Command::Hello, 7=>Command::Mixer(r.mixer_command()?),
        _ => return Err(invalid("unknown music IPC command")),
    };
    r.finish()?;
    Ok(Some(Request { id, command }))
}
