use super::{Error, Player, Track};

impl Player {
    pub fn first_track(&self) -> Option<&Track> {
        self.queue.first()
    }

    /// Reorder only the unplayed tail. The current track, history, ticket
    /// and audio state remain unchanged. Reject non-permutations atomically.
    pub fn reorder_upcoming(&mut self, order: &[usize]) -> Result<(), Error> {
        let start = self.index.ok_or(Error::NoTrack)? + 1;
        let tail = &self.queue[start..];
        if order.len() != tail.len() {
            return Err(Error::InvalidQueue);
        }
        let mut seen = vec![false; tail.len()];
        let mut replacement = Vec::with_capacity(tail.len());
        for &i in order {
            let item = tail.get(i).ok_or(Error::InvalidQueue)?;
            if std::mem::replace(&mut seen[i], true) {
                return Err(Error::InvalidQueue);
            }
            replacement.push(item.clone());
        }
        self.queue[start..].clone_from_slice(&replacement);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TrackKey, playback::{Event, Phase}};
    use std::num::NonZeroU64;

    #[test]
    fn reorder_changes_only_future_and_invalid_permutation_is_atomic() {
        let mut p = Player::new(NonZeroU64::new(1).unwrap());
        let tracks: Vec<_> = (1..=4).map(|id| {
            Track::new(TrackKey::new("test", &id.to_string()).unwrap(), 10_000).unwrap()
        }).collect();
        p.replace(tracks, 1).unwrap();
        p.receive(p.ticket(), Event::Ready).unwrap();
        p.receive(p.ticket(), Event::Progress { position_ms: 1234 }).unwrap();
        let ticket = p.ticket();
        assert_eq!(p.reorder_upcoming(&[1, 1]), Err(Error::InvalidQueue));
        assert_eq!(p.upcoming(2)[0].key().id(), "3");
        p.reorder_upcoming(&[1, 0]).unwrap();
        assert_eq!(p.current().unwrap().key().id(), "2");
        assert_eq!(p.first_track().unwrap().key().id(), "1");
        assert_eq!(p.upcoming(2)[0].key().id(), "4");
        assert_eq!(p.ticket(), ticket);
        assert_eq!(p.phase(), Phase::Playing);
        assert_eq!(p.position_ms(), 1234);
    }
}
