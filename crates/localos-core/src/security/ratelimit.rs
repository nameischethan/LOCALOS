//! Sliding-window rate limiter (std-only). Used to stop one LAN host from
//! flooding the user with pairing prompts.

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub struct RateLimiter {
    window: Duration,
    max_hits: usize,
    max_keys: usize,
    hits: HashMap<String, Vec<Instant>>,
}

impl RateLimiter {
    pub fn new(max_hits: usize, window: Duration) -> Self {
        RateLimiter {
            window,
            max_hits,
            max_keys: 1024,
            hits: HashMap::new(),
        }
    }

    /// Returns true (and records the hit) if `key` is still under its limit.
    pub fn check(&mut self, key: &str) -> bool {
        self.check_at(key, Instant::now())
    }

    pub fn check_at(&mut self, key: &str, now: Instant) -> bool {
        let window = self.window;
        if self.hits.len() >= self.max_keys {
            // Bound memory: drop keys whose hits have all expired.
            self.hits.retain(|_, v| {
                v.retain(|t| now.saturating_duration_since(*t) < window);
                !v.is_empty()
            });
            if self.hits.len() >= self.max_keys {
                return false; // under sustained attack from many sources, refuse new keys
            }
        }
        let list = self.hits.entry(key.to_string()).or_default();
        list.retain(|t| now.saturating_duration_since(*t) < window);
        if list.len() >= self.max_hits {
            return false;
        }
        list.push(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_up_to_limit_then_blocks() {
        let t0 = Instant::now();
        let mut rl = RateLimiter::new(3, Duration::from_secs(60));
        assert!(rl.check_at("a", t0));
        assert!(rl.check_at("a", t0 + Duration::from_secs(1)));
        assert!(rl.check_at("a", t0 + Duration::from_secs(2)));
        assert!(!rl.check_at("a", t0 + Duration::from_secs(3)));
    }

    #[test]
    fn keys_are_independent() {
        let t0 = Instant::now();
        let mut rl = RateLimiter::new(1, Duration::from_secs(60));
        assert!(rl.check_at("a", t0));
        assert!(!rl.check_at("a", t0));
        assert!(rl.check_at("b", t0));
    }

    #[test]
    fn window_expires() {
        let t0 = Instant::now();
        let mut rl = RateLimiter::new(1, Duration::from_secs(60));
        assert!(rl.check_at("a", t0));
        assert!(!rl.check_at("a", t0 + Duration::from_secs(59)));
        assert!(rl.check_at("a", t0 + Duration::from_secs(61)));
    }

    #[test]
    fn memory_is_bounded() {
        let t0 = Instant::now();
        let mut rl = RateLimiter::new(1, Duration::from_secs(60));
        for i in 0..1024 {
            assert!(rl.check_at(&format!("k{i}"), t0));
        }
        // Table is full of live keys: a new source is refused rather than growing memory.
        assert!(!rl.check_at("new", t0));
        // After the window passes, old keys are evicted and new ones fit again.
        assert!(rl.check_at("new", t0 + Duration::from_secs(120)));
    }
}
