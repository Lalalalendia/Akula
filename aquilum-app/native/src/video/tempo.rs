//! Non-shipping PCM tempo prototype for the Windows SourceReader/WASAPI path.
//! WSOLA-style overlap with one frame offset shared by every channel.
//! No platform I/O, decoder or player changes are admitted by this module.

const NORMAL: u8 = 4;
const MAX_FRAMES: u64 = u64::MAX / 8;

#[derive(Clone, Copy)]
struct Format {
    channels: usize,
    hop: usize,
    search: u64,
    step: usize,
    capacity: usize,
    quarters: u8,
}

impl Format {
    fn new(hz: u32, channels: usize, quarters: u8) -> Option<Self> {
        if !(8_000..=192_000).contains(&hz)
            || !(1..=8).contains(&channels)
            || !(2..=8).contains(&quarters)
        {
            return None;
        }
        let hz = hz as usize;
        Some(Self {
            channels,
            hop: hz / 50,
            search: (hz / 100) as u64,
            step: (hz / 12_000).max(1),
            capacity: hz / 2,
            quarters,
        })
    }

    fn media_frames(self, rendered: u64) -> u64 {
        rendered * u64::from(self.quarters) / u64::from(NORMAL)
    }

    fn output_frames(self, received: u64) -> u64 {
        received * u64::from(NORMAL) / u64::from(self.quarters)
    }
}

struct Tempo {
    format: Format,
    input: Vec<i16>,
    tail: Vec<i16>,
    first: u64,
    received: u64,
    emitted: u64,
    eof: bool,
}

impl Tempo {
    fn new(hz: u32, channels: usize, quarters: u8) -> Option<Self> {
        Some(Self {
            format: Format::new(hz, channels, quarters)?,
            input: Vec::new(),
            tail: Vec::new(),
            first: 0,
            received: 0,
            emitted: 0,
            eof: false,
        })
    }

    /// Reject unaligned, oversized or post-EOF writes without altering state.
    fn push(&mut self, pcm: &[i16]) -> bool {
        let c = self.format.channels;
        let frames = pcm.len() / c;
        if self.eof || pcm.len() % c != 0
            || frames > self.format.capacity - self.input.len() / c
            || self.received > MAX_FRAMES - frames as u64
        {
            return false;
        }
        self.input.extend_from_slice(pcm);
        self.received += frames as u64;
        true
    }

    fn finish(&mut self) {
        self.eof = true;
    }

    fn reset(&mut self) {
        self.input.clear();
        self.tail.clear();
        self.first = 0;
        self.received = 0;
        self.emitted = 0;
        self.eof = false;
    }

    /// Clock model for the caller: use played output frames, not decoded or
    /// merely queued frames. Real WASAPI integration must measure this.
    fn media_frames_played(&self, played: u64) -> u64 {
        self.format.media_frames(played.min(self.emitted)).min(self.received)
    }

    fn sample(&self, frame: u64, channel: usize) -> i16 {
        let Some(local) = frame.checked_sub(self.first) else { return 0 };
        if local >= (self.input.len() / self.format.channels) as u64 {
            return 0;
        }
        self.input[local as usize * self.format.channels + channel]
    }

    fn available(&self, nominal: u64) -> Option<usize> {
        let remaining = self.format.output_frames(self.received).saturating_sub(self.emitted);
        let hop = self.format.hop as u64;
        if self.eof {
            return (remaining != 0).then_some(remaining.min(hop) as usize);
        }
        let lookahead = if self.format.quarters == NORMAL {
            hop
        } else {
            self.format.search + 2 * hop
        };
        (remaining >= hop && self.received >= nominal + lookahead)
            .then_some(self.format.hop)
    }

    fn score(&self, start: u64) -> f64 {
        let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
        let c = self.format.channels;
        for i in (0..self.format.hop).step_by(self.format.step) {
            for ch in 0..c {
                let a = f64::from(self.tail[i * c + ch]);
                let b = f64::from(self.sample(start + i as u64, ch));
                xy += a * b;
                xx += a * a;
                yy += b * b;
            }
        }
        if xx == 0.0 || yy == 0.0 { 0.0 } else { xy / (xx * yy).sqrt() }
    }

    fn better(&self, candidate: u64, best: u64, best_score: f64, nominal: u64) -> (u64, f64) {
        let score = self.score(candidate);
        if score > best_score + 1e-12
            || ((score - best_score).abs() <= 1e-12
                && candidate.abs_diff(nominal) < best.abs_diff(nominal))
        {
            (candidate, score)
        } else {
            (best, best_score)
        }
    }

    fn aligned(&self, nominal: u64, count: usize) -> u64 {
        if self.tail.is_empty() || self.format.quarters == NORMAL {
            return nominal;
        }
        let high = (nominal + self.format.search)
            .min(self.received.saturating_sub(count as u64));
        let low = nominal.saturating_sub(self.format.search).max(self.first).min(high);
        let center = nominal.clamp(low, high);
        let mut best = center;
        let mut score = self.score(best);
        let step = self.format.step;
        for candidate in (low..=high).step_by(step) {
            (best, score) = self.better(candidate, best, score, nominal);
        }
        (best, score) = self.better(high, best, score, nominal);
        let start = best.saturating_sub(step as u64).max(low);
        let end = (best + step as u64).min(high);
        for candidate in start..=end {
            (best, score) = self.better(candidate, best, score, nominal);
        }
        best
    }

    fn mix(&self, start: u64, count: usize) -> Vec<i16> {
        let c = self.format.channels;
        let hop = self.format.hop as i64;
        let mut out = Vec::with_capacity(count * c);
        for i in 0..count {
            for ch in 0..c {
                let new = i64::from(self.sample(start + i as u64, ch));
                let old = if self.format.quarters == NORMAL {
                    new
                } else {
                    self.tail.get(i * c + ch).map_or(new, |&v| i64::from(v))
                };
                let at = i as i64;
                out.push(((old * (hop - at) + new * at) / hop) as i16);
            }
        }
        out
    }

    fn save_tail(&mut self, start: u64) {
        self.tail.clear();
        let c = self.format.channels;
        let hop = self.format.hop as u64;
        for i in 0..hop {
            for ch in 0..c {
                let sample = self.sample(start + hop + i, ch);
                self.tail.push(sample);
            }
        }
    }

    fn discard_past(&mut self) {
        let next = self.format.media_frames(self.emitted);
        let keep = self.format.search + self.format.hop as u64;
        let first = next.saturating_sub(keep).max(self.first).min(self.received);
        let remove = (first - self.first) as usize * self.format.channels;
        self.input.drain(..remove);
        self.first = first;
    }

    /// Produce at most one 20 ms output block. Backpressure is explicit.
    /// No implicit silence insertion during ordinary streaming starvation.
    fn pull(&mut self) -> Option<Vec<i16>> {
        let nominal = self.format.media_frames(self.emitted);
        let count = self.available(nominal)?;
        let start = self.aligned(nominal, count);
        let out = self.mix(start, count);
        self.save_tail(start);
        self.emitted += count as u64;
        self.discard_past();
        Some(out)
    }
}

#[path = "tempo_tests.rs"]
mod tests;
