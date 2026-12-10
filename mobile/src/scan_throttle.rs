use std::time::{Duration, Instant};

pub const DECODE_INTERVAL: Duration = Duration::from_millis(100);
pub const SCAN_COOLDOWN: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct ScanThrottle {
    last_decode_attempt: Option<Instant>,
    last_scan: Option<Instant>,
}

impl ScanThrottle {
    pub fn should_decode(&mut self, now: Instant) -> bool {
        if self
            .last_scan
            .is_some_and(|last| now.saturating_duration_since(last) < SCAN_COOLDOWN)
            || self
                .last_decode_attempt
                .is_some_and(|last| now.saturating_duration_since(last) < DECODE_INTERVAL)
        {
            return false;
        }

        self.last_decode_attempt = Some(now);
        true
    }

    pub fn register_scan(&mut self, now: Instant) {
        self.last_scan = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::{ScanThrottle, DECODE_INTERVAL, SCAN_COOLDOWN};
    use std::time::{Duration, Instant};

    #[test]
    fn limits_decode_attempts_to_ten_per_second() {
        let start = Instant::now();
        let mut throttle = ScanThrottle::default();

        assert!(throttle.should_decode(start));
        assert!(!throttle.should_decode(start + DECODE_INTERVAL - Duration::from_millis(1)));
        assert!(throttle.should_decode(start + DECODE_INTERVAL));
    }

    #[test]
    fn allows_another_scan_after_cooldown_without_comparing_barcodes() {
        let start = Instant::now();
        let mut throttle = ScanThrottle::default();
        assert!(throttle.should_decode(start));
        throttle.register_scan(start);

        assert!(!throttle.should_decode(start + SCAN_COOLDOWN - Duration::from_millis(1)));
        assert!(throttle.should_decode(start + SCAN_COOLDOWN));
    }
}
