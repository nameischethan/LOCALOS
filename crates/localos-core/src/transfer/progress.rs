//! Transfer speed / ETA tracking. Std-only.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub done: u64,
    pub total: u64,
    pub speed_bps: f64,
    pub eta_secs: Option<u64>,
}

pub struct Progress {
    total: u64,
    done: u64,
    last_tick: Instant,
    last_done: u64,
    ema_bps: Option<f64>,
    last_emit: Option<Instant>,
}

impl Progress {
    /// `already_done` is the number of bytes skipped because of a resumed transfer.
    pub fn new(total: u64, already_done: u64) -> Self {
        Self::new_at(total, already_done, Instant::now())
    }

    pub fn new_at(total: u64, already_done: u64, now: Instant) -> Self {
        let done = already_done.min(total);
        Progress {
            total,
            done,
            last_tick: now,
            last_done: done,
            ema_bps: None,
            last_emit: None,
        }
    }

    pub fn advance(&mut self, bytes: u64) {
        self.done = (self.done + bytes).min(self.total);
    }

    pub fn done(&self) -> u64 {
        self.done
    }

    pub fn snapshot(&mut self) -> Snapshot {
        self.snapshot_at(Instant::now())
    }

    /// Speed is an exponential moving average over >=200 ms windows so the
    /// number shown in the UI does not jitter.
    pub fn snapshot_at(&mut self, now: Instant) -> Snapshot {
        let elapsed = now.saturating_duration_since(self.last_tick);
        if elapsed >= Duration::from_millis(200) {
            let instant_bps = (self.done - self.last_done) as f64 / elapsed.as_secs_f64();
            self.ema_bps = Some(match self.ema_bps {
                Some(previous) => 0.7 * previous + 0.3 * instant_bps,
                None => instant_bps,
            });
            self.last_tick = now;
            self.last_done = self.done;
        }
        let speed = self.ema_bps.unwrap_or(0.0);
        let remaining = self.total.saturating_sub(self.done);
        let eta_secs = if remaining == 0 {
            Some(0)
        } else if speed > 1.0 {
            Some((remaining as f64 / speed).ceil() as u64)
        } else {
            None
        };
        Snapshot {
            done: self.done,
            total: self.total,
            speed_bps: speed,
            eta_secs,
        }
    }

    /// Limits UI events to ~10 per second.
    pub fn should_emit(&mut self) -> bool {
        self.should_emit_at(Instant::now())
    }

    pub fn should_emit_at(&mut self, now: Instant) -> bool {
        match self.last_emit {
            Some(previous)
                if now.saturating_duration_since(previous) < Duration::from_millis(100) =>
            {
                false
            }
            _ => {
                self.last_emit = Some(now);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_speed_and_eta() {
        let t0 = Instant::now();
        let mut p = Progress::new_at(10_000, 0, t0);
        p.advance(1_000);
        let s = p.snapshot_at(t0 + Duration::from_secs(1));
        assert_eq!(s.done, 1_000);
        assert!((s.speed_bps - 1_000.0).abs() < 1.0);
        assert_eq!(s.eta_secs, Some(9));
    }

    #[test]
    fn no_eta_before_first_sample() {
        let t0 = Instant::now();
        let mut p = Progress::new_at(10_000, 0, t0);
        p.advance(500);
        let s = p.snapshot_at(t0 + Duration::from_millis(50));
        assert_eq!(s.eta_secs, None);
        assert_eq!(s.speed_bps, 0.0);
    }

    #[test]
    fn resumed_transfer_does_not_inflate_speed() {
        let t0 = Instant::now();
        let mut p = Progress::new_at(10_000, 8_000, t0);
        p.advance(500);
        let s = p.snapshot_at(t0 + Duration::from_secs(1));
        assert_eq!(s.done, 8_500);
        assert!((s.speed_bps - 500.0).abs() < 1.0);
        assert_eq!(s.eta_secs, Some(3));
    }

    #[test]
    fn clamps_to_total_and_reports_zero_eta_when_done() {
        let t0 = Instant::now();
        let mut p = Progress::new_at(100, 0, t0);
        p.advance(500);
        let s = p.snapshot_at(t0 + Duration::from_secs(1));
        assert_eq!(s.done, 100);
        assert_eq!(s.eta_secs, Some(0));
    }

    #[test]
    fn emit_is_throttled() {
        let t0 = Instant::now();
        let mut p = Progress::new_at(100, 0, t0);
        assert!(p.should_emit_at(t0));
        assert!(!p.should_emit_at(t0 + Duration::from_millis(40)));
        assert!(p.should_emit_at(t0 + Duration::from_millis(150)));
    }
}
