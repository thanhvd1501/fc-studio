//! Sample-driven, lock-free master transport clock.
//!
//! The callback advances this clock only for samples actually consumed from
//! the PCM ring. Underruns and pauses therefore freeze both audio and preview.
use std::sync::atomic::{AtomicU64, Ordering};

pub const CLOCK_SAMPLE_RATE: u64 = 48_000;
const FRAME_BITS: u32 = 40;
const FRAME_MASK: u64 = (1 << FRAME_BITS) - 1;
const PLAYING: u64 = 1 << 63;
const GENERATION_MASK: u64 = (PLAYING - 1) & !FRAME_MASK;
const GENERATION_STEP: u64 = 1 << FRAME_BITS;

/// Master transport clock in canonical 48 kHz stereo frames.
///
/// Position, seek generation and playing flag share one atomic word so a
/// callback can never overwrite a concurrent UI seek with stale sample time.
#[derive(Debug)]
pub struct MasterClock {
    transport: AtomicU64,
    duration_frames: u64,
}

impl MasterClock {
    pub fn new(duration_ms: u64) -> Self {
        Self::from_duration_frames(duration_ms.saturating_mul(CLOCK_SAMPLE_RATE) / 1_000)
    }
    pub fn from_duration_frames(duration_frames: u64) -> Self {
        Self {
            transport: AtomicU64::new(0),
            duration_frames: duration_frames.min(FRAME_MASK),
        }
    }
    pub fn play(&self) {
        let mut state = self.transport.load(Ordering::Acquire);
        while state & PLAYING == 0 && (state & FRAME_MASK) < self.duration_frames {
            match self.transport.compare_exchange_weak(
                state,
                state | PLAYING,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(current) => state = current,
            }
        }
    }
    pub fn pause(&self) {
        self.transport.fetch_and(!PLAYING, Ordering::AcqRel);
    }
    pub fn seek_ms(&self, position_ms: u64) {
        self.seek_frame(position_ms.saturating_mul(CLOCK_SAMPLE_RATE) / 1_000);
    }
    pub fn seek_frame(&self, frame: u64) {
        let frame = frame.min(self.duration_frames);
        let mut old = self.transport.load(Ordering::Acquire);
        loop {
            let generation = old.wrapping_add(GENERATION_STEP) & GENERATION_MASK;
            let playing = if frame == self.duration_frames {
                0
            } else {
                old & PLAYING
            };
            let next = playing | generation | frame;
            match self.transport.compare_exchange_weak(
                old,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(current) => old = current,
            }
        }
    }
    pub fn current_time_ms(&self) -> u64 {
        self.current_frame() * 1_000 / CLOCK_SAMPLE_RATE
    }
    pub fn current_frame(&self) -> u64 {
        self.transport.load(Ordering::Acquire) & FRAME_MASK
    }
    pub fn position_frames(&self) -> u64 {
        self.current_frame()
    }
    pub fn is_playing(&self) -> bool {
        self.transport.load(Ordering::Acquire) & PLAYING != 0
    }
    pub fn duration_frames(&self) -> u64 {
        self.duration_frames
    }
    pub(crate) fn snapshot(&self) -> (u64, u64, bool) {
        let state = self.transport.load(Ordering::Acquire);
        (
            state & GENERATION_MASK,
            state & FRAME_MASK,
            state & PLAYING != 0,
        )
    }
    /// Called only after a matching PCM frame has been consumed. A concurrent
    /// seek or pause wins, and old queued samples cannot move the new cursor.
    pub(crate) fn commit_frame(&self, generation: u64, frame: u64) -> bool {
        let mut old = self.transport.load(Ordering::Acquire);
        let frame = frame.min(self.duration_frames);
        while old & GENERATION_MASK == generation && old & PLAYING != 0 {
            let next = (old & !FRAME_MASK) | frame;
            let next = if frame == self.duration_frames {
                next & !PLAYING
            } else {
                next
            };
            match self.transport.compare_exchange_weak(
                old,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(current) => old = current,
            }
        }
        false
    }
}
impl Default for MasterClock {
    fn default() -> Self {
        Self::new(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pause_seek_and_sample_clock_are_exact() {
        let clock = MasterClock::new(1_000);
        clock.seek_ms(250);
        assert_eq!(clock.current_frame(), 12_000);
        assert!(!clock.is_playing());
        clock.play();
        let (generation, _, _) = clock.snapshot();
        clock.commit_frame(generation, 12_048);
        assert_eq!(clock.current_time_ms(), 251);
        clock.pause();
        clock.commit_frame(generation, 12_096);
        assert_eq!(clock.current_time_ms(), 251);
        clock.seek_ms(u64::MAX);
        assert_eq!(clock.current_time_ms(), 1_000);
    }
    #[test]
    fn stale_callback_can_never_overwrite_seek() {
        let clock = MasterClock::new(10_000);
        clock.play();
        let (old_generation, _, _) = clock.snapshot();
        clock.seek_ms(5_000);
        clock.commit_frame(old_generation, 42);
        assert_eq!(clock.current_time_ms(), 5_000);
        let (generation, _, _) = clock.snapshot();
        clock.commit_frame(generation, 240_048);
        assert_eq!(clock.current_time_ms(), 5_001);
    }
    #[test]
    fn reaching_end_stops_clock() {
        let clock = MasterClock::new(1);
        clock.play();
        let (generation, _, _) = clock.snapshot();
        clock.commit_frame(generation, 48);
        assert!(!clock.is_playing());
        assert_eq!(clock.current_time_ms(), 1);
    }
}
