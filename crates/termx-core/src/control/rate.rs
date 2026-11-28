//! A token bucket: a burst of requests at once, then a steady rate.

use std::time::{Duration, Instant};

/// Allows `capacity` requests at once, then one every `interval`.
#[derive(Debug, Clone)]
pub struct RateLimiter {
    capacity: u32,
    interval: Duration,
    tokens: f64,
    last: Option<Instant>,
}

impl RateLimiter {
    /// A full bucket.
    #[must_use]
    pub fn new(capacity: u32, interval: Duration) -> Self {
        Self {
            capacity: capacity.max(1),
            interval: interval.max(Duration::from_millis(1)),
            tokens: f64::from(capacity.max(1)),
            last: None,
        }
    }

    /// Takes one request at `now`, or says how long to wait for one.
    ///
    /// # Errors
    ///
    /// The time until a request is allowed again.
    pub fn take(&mut self, now: Instant) -> Result<(), Duration> {
        if let Some(last) = self.last {
            let earned =
                now.saturating_duration_since(last).as_secs_f64() / self.interval.as_secs_f64();
            self.tokens = (self.tokens + earned).min(f64::from(self.capacity));
        }
        self.last = Some(now);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return Ok(());
        }
        Err(self.interval.mul_f64(1.0 - self.tokens))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_then_one_per_interval() {
        let start = Instant::now();
        let mut limiter = RateLimiter::new(3, Duration::from_secs(10));
        for _ in 0..3 {
            assert!(limiter.take(start).is_ok());
        }
        let wait = limiter.take(start).unwrap_err();
        assert!(wait <= Duration::from_secs(10) && wait > Duration::from_secs(9));
        assert!(limiter.take(start + Duration::from_secs(5)).is_err());
        assert!(limiter.take(start + Duration::from_secs(10)).is_ok());
        assert!(limiter.take(start + Duration::from_secs(11)).is_err());
        // Never more than the burst, however long it waited.
        let later = start + Duration::from_secs(3600);
        for _ in 0..3 {
            assert!(limiter.take(later).is_ok());
        }
        assert!(limiter.take(later).is_err());
    }
}
