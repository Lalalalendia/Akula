//! Version 5 of the private, bounded host/helper pipe protocol.
//! No OS imports, sockets, paths, credentials, or playback history.
mod fields;
mod frame;
mod request;
mod reply; pub mod client; pub mod supervisor;
pub use frame::MAX_PAYLOAD;
pub use request::{read_request, write_request};
pub use reply::{read_reply, write_reply};
use super::{Control, MediaStatus, ProbeError};

const REQUEST: u8 = 1;
const REPLY: u8 = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    List,
    Select { listing: u64, index: u8 },
    Status { selection: u64 },
    Control { selection: u64, command: Control },
    Clear { selection: u64 },
    Confirm { selection: u64 },
    Hello, Mixer(crate::volume::channel::Command<u64>),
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
    Confirmed,
    Ready, Mixer(crate::volume::channel::Answer),
    Error(Fault),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reply { pub id: u64, pub response: Response }

// The service must additionally require strictly increasing request IDs,
// revision-scoped selection, one outstanding request and exact reply match.
// Successful List/Select uses that request ID as its revision. No retry.
