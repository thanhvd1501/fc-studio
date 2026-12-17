//! Presentation policy only; the editor and exporter keep their own clocks.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameKey {
    pub(crate) revision: u64,
    pub(crate) index: u32,
    pub(crate) filtered: bool,
}

#[derive(Default)]
pub(crate) struct PreviewSchedule {
    presented: Option<FrameKey>,
    started: Option<Instant>,
    finished: Option<Instant>,
    fps: f32,
}

impl PreviewSchedule {
    pub(crate) fn wait(&self, now: Instant, playing: bool, fps: u32) -> Duration {
        if !playing {
            return Duration::ZERO;
        }
        let period = Duration::from_secs_f64(1.0 / f64::from(fps));
        self.started.map_or(Duration::ZERO, |last| {
            period.saturating_sub(now.saturating_duration_since(last))
        })
    }

    pub(crate) fn needs_frame(&self, key: FrameKey) -> bool {
        self.presented != Some(key)
    }

    pub(crate) fn invalidate(&mut self) {
        self.presented = None;
    }

    pub(crate) fn present(&mut self, key: FrameKey, started: Instant, finished: Instant) {
        self.presented = Some(key);
        self.started = Some(started);
        self.fps = self.finished.map_or(0.0, |last| {
            let gap = finished.saturating_duration_since(last);
            if gap.is_zero() || gap > Duration::from_millis(200) {
                0.0
            } else {
                1.0 / gap.as_secs_f32()
            }
        });
        self.finished = Some(finished);
    }

    pub(crate) fn recent_fps(&self, now: Instant) -> f32 {
        match self.finished {
            Some(finished) if now.saturating_duration_since(finished) <= Duration::from_millis(200) => self.fps,
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(revision: u64, index: u32, filtered: bool) -> FrameKey {
        FrameKey { revision, index, filtered }
    }

    #[test]
    fn paused_only_invalidates_for_changes_and_recovery() {
        let now = Instant::now();
        let mut schedule = PreviewSchedule::default();
        let first = key(0, 0, false);
        assert!(schedule.needs_frame(first));
        schedule.present(first, now, now);
        assert!(!schedule.needs_frame(first));
        assert!(schedule.needs_frame(key(1, 0, false))); // project edit
        assert!(schedule.needs_frame(key(0, 1, false))); // seek
        assert!(schedule.needs_frame(key(0, 0, true))); // async EQ
        assert!(schedule.wait(now, false, 30).is_zero());
        schedule.invalidate(); // surface, geometry, shader, or media ready
        assert!(schedule.needs_frame(first));
    }

    #[test]
    fn playing_caps_preview_at_30_or_60_and_never_catches_up() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut schedule = PreviewSchedule::default();
        let first = key(0, 0, false);
        assert!(schedule.wait(start, true, 30).is_zero());
        schedule.present(first, start, at(2));
        assert!(!schedule.needs_frame(first));
        assert!(!schedule.wait(at(33), true, 30).is_zero());
        assert!(schedule.wait(at(34), true, 30).is_zero());
        assert!(!schedule.wait(at(16), true, 60).is_zero());
        assert!(schedule.wait(at(17), true, 60).is_zero());
        schedule.present(key(0, 20, false), at(300), at(302));
        assert!(!schedule.wait(at(310), true, 30).is_zero());
        assert_eq!(schedule.recent_fps(at(600)), 0.0);
    }
}
