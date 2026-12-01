//! Serial helper service on one private stream; no backend until after Hello and List.
//! Consent is a host-mediated protocol state, not OS authentication.
use super::{Backend, Fault, Operation, Response, Token, actor::Actor};
use super::Scope;
use crate::external::ipc as wire;
use wire::{Command, Request};
use std::io::{self, Read, Write};
fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}
fn wire_fault(f: Fault) -> wire::Fault {
    match f {
        Fault::Contract(e) => wire::Fault::Contract(e),
        Fault::Native => wire::Fault::Native,
        Fault::Stale => wire::Fault::Stale,
    }
}
fn response(r: Response) -> wire::Response {
    match r {
        Response::Listed { names, .. } => wire::Response::Listed(names),
        Response::Selected { status, .. } => wire::Response::Selected(status),
        Response::Status(s) => wire::Response::Status(s), Response::Confirmed => wire::Response::Confirmed,
        Response::Accepted(value) => wire::Response::Accepted(value),
        Response::Cleared => wire::Response::Cleared, Response::Mixer(answer)=>wire::Response::Mixer(answer),
    }
}

fn dispatch<B: Backend>(
    actor: &mut Actor<B>, approved: &mut Option<Token>, request: Request, scope: &Scope,
) -> wire::Response {
    let id = scope.token(request.id);
    let result = match request.command {
        Command::List => {
            *approved = None;
            actor.execute(id, Operation::List).map(response)
        }
        Command::Select { listing, index } => {
            *approved = None;
            // A stale listing must not leave the previous selection usable.
            actor.clear();
            actor.execute(id, Operation::Select { listing: scope.token(listing), index: index as usize }).map(response)
        }
        Command::Confirm { selection } => {
            let selected = scope.token(selection);
            actor.execute(id, Operation::Confirm { selection: selected }).map(|reply| {
                *approved = Some(selected); response(reply)
            })
        }
        Command::Status { selection } =>
            actor.execute(id, Operation::Status { selection: scope.token(selection) }).map(response),
        Command::Control { selection, command } => {
            let selected = scope.token(selection);
            if *approved != Some(selected) { Err(Fault::Stale) }
            else { actor.execute(id, Operation::Control { selection: selected, command }).map(response) }
        }
        Command::Clear { selection } => {
            *approved = None;
            actor.execute(id, Operation::Clear { selection: scope.token(selection) }).map(response)
        }
        Command::Hello => Err(Fault::Stale), Command::Mixer(command)=>actor.execute(id,Operation::Mixer(command.map(|revision|scope.token(revision)))).map(response),
    };
    match result {
        Ok(value) => value,
        Err(fault) => {
            *approved = None;
            actor.clear();
            wire::Response::Error(wire_fault(fault))
        }
    }
}

/// Hello confirms only the wire version; it does not claim WinRT is available.
/// Each request is decoded, executed at most once and flushed before reading
/// the next. Transport errors are terminal, and no response is ever replayed.
/// The caller owns pipe and process deadlines; this function is synchronous.
pub fn serve<B: Backend>(
    input: &mut impl Read, output: &mut impl Write, open: impl FnOnce() -> Result<B, Fault>,
) -> io::Result<()> {
    let Some(hello) = wire::read_request(input)? else { return Ok(()); };
    if hello.command != Command::Hello { return Err(invalid("music IPC requires Hello first")); }
    wire::write_reply(output, &wire::Reply { id: hello.id, response: wire::Response::Ready })?;
    let scope = Scope::new().map_err(|_| invalid("music token scope exhausted"))?;
    let mut last = hello.id;
    let mut open = Some(open);
    let mut actor = None;
    let mut approved = None;
    while let Some(request) = wire::read_request(input)? {
        if request.id <= last || request.command == Command::Hello {
            return Err(invalid("replayed request or repeated music IPC Hello"));
        }
        last = request.id;
        if actor.is_none() && matches!(request.command,Command::List|Command::Mixer(crate::volume::channel::Command::List)) {
            let factory = open.take().ok_or_else(|| invalid("music backend already opened"))?;
            match factory() {
                Ok(backend) => actor = Some(Actor::new(backend)),
                Err(fault) => {
                    wire::write_reply(output, &wire::Reply {
                        id: request.id, response: wire::Response::Error(wire_fault(fault)),
                    })?;
                    return Err(io::Error::other("music backend unavailable"));
                }
            }
        }
        let response = match &mut actor {
            Some(actor) => dispatch(actor, &mut approved, request, &scope),
            None if matches!(request.command,Command::Mixer(_))=>wire::Response::Mixer(crate::volume::channel::Answer::Unavailable),
            None => wire::Response::Error(wire::Fault::Stale),
        };
        wire::write_reply(output, &wire::Reply { id: request.id, response })?;
    }
    Ok(())
}
