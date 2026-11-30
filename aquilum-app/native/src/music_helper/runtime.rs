//! Candidate-only build identity and asynchronous supervised launch.
//! No runtime environment lookup, path override, or fallback after admission failure.
use super::stdio::Session;
use super::super::{pin_current, ImageIdentity, MAX_IMAGE_BYTES};
use akula_music_wasapi_lab::external::{
    ipc::supervisor::{Owner, Supervisor, Transport},
    worker::HelperWorker,
};
use std::{io, sync::atomic::{AtomicBool, Ordering}, time::Duration};

static ACTIVE: AtomicBool = AtomicBool::new(false);
struct Lease;
impl Lease {
    fn acquire() -> io::Result<Self> {
        ACTIVE.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self).map_err(|_| io::Error::other("previous music helper is still closing"))
    }
}
impl Drop for Lease {
    fn drop(&mut self) { ACTIVE.store(false, Ordering::Release); }
}
// The session, including job and process handles, drops before the admission lease.
struct CandidateOwner { session: Session, _lease: Lease }
impl Owner for CandidateOwner {
    fn cancel(&mut self) -> io::Result<()> { self.session.cancel() }
}

fn identity(bytes: &str, hash: &str) -> Option<ImageIdentity> {
    let bytes = bytes.parse::<u64>().ok()?;
    if !(64..=MAX_IMAGE_BYTES).contains(&bytes) || hash.len() != 64 || !hash.is_ascii() { return None; }
    let mut sha256 = [0; 32];
    for (i, out) in sha256.iter_mut().enumerate() {
        *out = u8::from_str_radix(&hash[i*2..i*2+2], 16).ok()?;
    }
    Some(ImageIdentity { bytes, sha256 })
}

/// None is only the existing unbound developer preview. A candidate with any
/// identity input always uses the helper, including when identity/launch fails.
pub(crate) fn start_candidate() -> Option<Result<HelperWorker, ()>> {
    let bound = match (option_env!("AKULA_MUSIC_HELPER_BYTES"), option_env!("AKULA_MUSIC_HELPER_SHA256")) {
        (None, None) => return None,
        (Some(bytes), Some(hash)) => identity(bytes, hash),
        _ => None,
    };
    Some((|| {
        let bound = bound.ok_or(())?;
        let supervisor = Supervisor::start(move || {
            let lease = Lease::acquire()?;
            let mut session = Session::launch(pin_current(bound)?)?;
            let pipes = session.take_pipes()?;
            Ok(Transport { owner: CandidateOwner { session, _lease: lease },
                reader: pipes.output, writer: pipes.input, diagnostics: pipes.diagnostics })
        }, Duration::from_secs(12)).map_err(|_| ())?;
        HelperWorker::new(supervisor).map_err(|_| ())
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn candidate_identity_requires_exact_bounded_hex() {
        let h = "ab".repeat(32);
        let id = identity("128", &h).unwrap();
        assert_eq!(id.bytes, 128); assert_eq!(id.sha256, [0xab; 32]);
        for bad in ["0", "63", "134217729", "-1", "x"] { assert!(identity(bad, &h).is_none()); }
        for bad in ["", "ff", &"z".repeat(64), &"я".repeat(32)] { assert!(identity("128", bad).is_none()); }
    }
    #[test]
    fn candidate_admission_releases_only_after_lease_drop() {
        let lease = Lease::acquire().unwrap();
        assert!(Lease::acquire().is_err());
        drop(lease);
        assert!(Lease::acquire().is_ok());
    }
}
