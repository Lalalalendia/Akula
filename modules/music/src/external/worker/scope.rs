//! Scoped worker identity and shared lifecycle errors.
use std::sync::atomic::{AtomicU64, Ordering};

/// Opaque token scoped to one worker lifetime and one request.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Token { owner:u64, request:u64 }

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
/// Connection-local issuer; callers cannot fabricate another issuer's tokens.
pub struct Scope(u64);
impl Scope {
    pub fn new() -> Result<Self, WorkerError> {
        loop {
            let current = NEXT_OWNER.load(Ordering::Acquire);
            let next = current.checked_add(1).ok_or(WorkerError::Exhausted)?;
            if NEXT_OWNER.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire).is_ok() { return Ok(Self(current)); }
        }
    }
    pub fn token(&self, request:u64) -> Token { Token { owner:self.0, request } }
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Phase {Opening,Ready,Failed,Closed}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum WorkerError {Busy,NotReady,Closed,Exhausted,Spawn,Panicked,Protocol}
