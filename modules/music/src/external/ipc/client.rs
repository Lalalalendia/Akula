//! Synchronous private-pipe client; run only on a supervised background owner.
//! No process launch, WinRT, automatic retry or persistent account state.
use super::{Command, Fault, Request, Response, read_reply, write_request};
use crate::external::{Control, MediaStatus}; mod mixer;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

/// A revision is valid only on the connection that issued it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Revision { owner: u64, request: u64 }

#[derive(Debug)]
pub enum ClientError {
    Transport(io::Error),
    Protocol,
    Remote(Fault),
    Stale,
    Unconfirmed,
    Closed,
    Exhausted,
}
struct Selected {
    revision: Revision,
    source: String,
    approved: bool,
}
pub struct Client<R, W> {
    reader: R,
    writer: W,
    owner: u64,
    next: u64,
    closed: bool,
    listing: Option<(Revision, usize)>,
    selected: Option<Selected>, mixer:crate::volume::channel::Gate<Revision>,
}

impl<R: Read, W: Write> Client<R, W> {
    pub fn connect(reader: R, writer: W) -> Result<Self, ClientError> {
        let owner = loop {
            let current = NEXT_OWNER.load(Ordering::Acquire);
            let next = current.checked_add(1).ok_or(ClientError::Exhausted)?;
            if NEXT_OWNER.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire).is_ok() { break current; }
        };
        let mut client = Self { reader, writer, owner, next: 1, closed: false, listing: None, selected: None,mixer:Default::default() };
        client.exchange(Command::Hello)?;
        Ok(client)
    }
    pub fn is_closed(&self) -> bool { self.closed }

    fn invalidate(&mut self) { self.listing = None; self.selected = None; }
    fn terminate<T>(&mut self, error: ClientError) -> Result<T, ClientError> {
        self.invalidate();
        self.closed = true;self.mixer.clear();
        Err(error)
    }
    fn check_open(&self) -> Result<(), ClientError> {
        if self.closed { Err(ClientError::Closed) } else { Ok(()) }
    }
    fn stale<T>(&mut self, error: ClientError) -> Result<T, ClientError> {
        self.invalidate();
        Err(error)
    }
    fn exchange(&mut self, command: Command) -> Result<(Revision, Response), ClientError> {
        self.check_open()?;
        let id = self.next;
        let Some(next) = id.checked_add(1) else { return self.terminate(ClientError::Exhausted); };
        self.next = next;
        let result = (|| {
            write_request(&mut self.writer, &Request { id, command })?;
            read_reply(&mut self.reader)?.ok_or_else(||
                io::Error::new(io::ErrorKind::UnexpectedEof, "music helper closed without reply"))
        })();
        let reply = match result {
            Ok(reply) => reply,
            Err(error) => return self.terminate(ClientError::Transport(error)),
        };
        if reply.id != id { return self.terminate(ClientError::Protocol); }
        if let Response::Error(fault) = &reply.response {
            let fault = *fault;
            // Native startup failure can close the server; do not retry on this stream.
            if fault == Fault::Native || command == Command::Hello {
                return self.terminate(ClientError::Remote(fault));
            }
            return self.stale(ClientError::Remote(fault));
        }
        let valid = matches!((command, &reply.response),
            (Command::Hello, Response::Ready)
            | (Command::List, Response::Listed(_))
            | (Command::Select { .. }, Response::Selected(_))
            | (Command::Confirm { .. }, Response::Confirmed)
            | (Command::Status { .. }, Response::Status(_))
            | (Command::Control { .. }, Response::Accepted(_))
            | (Command::Clear { .. }, Response::Cleared) | (Command::Mixer(_),Response::Mixer(_)));
        if !valid { return self.terminate(ClientError::Protocol); }
        Ok((Revision { owner: self.owner, request: id }, reply.response))
    }
    pub fn list(&mut self) -> Result<(Revision, Vec<String>), ClientError> {
        self.check_open()?;
        self.invalidate();
        let (revision, Response::Listed(names)) = self.exchange(Command::List)? else { unreachable!() };
        self.listing = Some((revision, names.len()));
        Ok((revision, names))
    }
    pub fn select(&mut self, listing: Revision, index: usize) -> Result<(Revision, MediaStatus), ClientError> {
        self.check_open()?;
        self.selected = None;
        if !self.listing.is_some_and(|(r, n)| r == listing && index < n) {
            return self.stale(ClientError::Stale);
        }
        // A decoded list contains at most 64 entries.
        let (revision, Response::Selected(status)) = self.exchange(Command::Select {
            listing: listing.request, index: index as u8,
        })? else { unreachable!() };
        self.selected = Some(Selected { revision, source: status.source.clone(), approved: false });
        Ok((revision, status))
    }
    fn require(&mut self, revision: Revision, approved: bool) -> Result<(), ClientError> {
        self.check_open()?;
        match &self.selected {
            Some(s) if s.revision == revision => {
                if approved && !s.approved { return self.stale(ClientError::Unconfirmed); }
                Ok(())
            }
            _ => self.stale(ClientError::Stale),
        }
    }
    /// The caller must invoke this only after explicit user review.
    pub fn confirm(&mut self, selection: Revision) -> Result<(), ClientError> {
        self.require(selection, false)?;
        self.exchange(Command::Confirm { selection: selection.request })?;
        self.selected.as_mut().expect("confirmed selection").approved = true;
        Ok(())
    }
    pub fn status(&mut self, selection: Revision) -> Result<MediaStatus, ClientError> {
        self.require(selection, false)?;
        let (_, Response::Status(status)) = self.exchange(Command::Status { selection: selection.request })?
            else { unreachable!() };
        if self.selected.as_ref().is_none_or(|s| s.source != status.source) {
            return self.stale(ClientError::Stale);
        }
        Ok(status)
    }
    /// Rejected (false) does not mean transport failed. Neither result proves rendered audio.
    pub fn control(&mut self, selection: Revision, command: Control) -> Result<bool, ClientError> {
        self.require(selection, true)?;
        let (_, Response::Accepted(accepted)) = self.exchange(Command::Control {
            selection: selection.request, command,
        })? else { unreachable!() };
        Ok(accepted)
    }
    pub fn clear(&mut self, selection: Revision) -> Result<(), ClientError> {
        self.require(selection, false)?;
        self.invalidate();
        self.exchange(Command::Clear { selection: selection.request })?;
        Ok(())
    }
}
