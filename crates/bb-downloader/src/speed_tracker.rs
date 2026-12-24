use std::time::Instant;

/// Statistics snapshot returned by `SpeedTracker::tick`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedStats {
    pub speed_bytes_per_sec: u64,
    pub progress_pct: f64,
    pub remaining_time_sec: u64,
    pub downloaded_bytes: u64,
}

/// Exponential moving average speed and progress tracker.
#[derive(Debug)]
pub struct SpeedTracker {
    alpha: f64,
    total_bytes: u64,
    last_tick_bytes: u64,
    last_tick_time: Instant,
    smoothed_speed: f64,
}

impl SpeedTracker {
    /// Creates a new speed tracker with exponential smoothing factor `alpha` (default 0.3).
    #[must_use]
    pub fn new(alpha: f64) -> Self {
        let now = Instant::now();
        Self {
            alpha,
            total_bytes: 0,
            last_tick_bytes: 0,
            last_tick_time: now,
            smoothed_speed: 0.0,
        }
    }

    /// Records newly downloaded byte chunk.
    pub fn record_bytes(&mut self, bytes: u64) {
        self.total_bytes = self.total_bytes.saturating_add(bytes);
    }

    /// Returns the total bytes downloaded so far.
    #[must_use]
    pub const fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Ticks the speed tracker, updating smoothed speed and calculating progress.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn tick(&mut self, total_size: u64, now: Instant) -> SpeedStats {
        let time_diff = now.duration_since(self.last_tick_time).as_secs_f64();

        if time_diff > 0.0 {
            let bytes_diff = self.total_bytes.saturating_sub(self.last_tick_bytes);
            let instant_speed = bytes_diff as f64 / time_diff;

            if self.smoothed_speed < 1.0 {
                self.smoothed_speed = instant_speed;
            } else {
                self.smoothed_speed =
                    self.alpha * instant_speed + (1.0 - self.alpha) * self.smoothed_speed;
            }

            self.last_tick_time = now;
            self.last_tick_bytes = self.total_bytes;
        }

        let speed = if self.smoothed_speed < 1.0 {
            0
        } else {
            self.smoothed_speed.round() as u64
        };

        let progress_pct = if total_size > 0 {
            ((self.total_bytes as f64 / total_size as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };

        let remaining_time_sec = if total_size > self.total_bytes && speed > 0 {
            (total_size - self.total_bytes) / speed
        } else {
            0
        };

        SpeedStats {
            speed_bytes_per_sec: speed,
            progress_pct,
            remaining_time_sec,
            downloaded_bytes: self.total_bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_speed_tracker_progression() {
        let mut tracker = SpeedTracker::new(0.3);
        let start = tracker.last_tick_time;

        tracker.record_bytes(1_000_000);
        let stats1 = tracker.tick(5_000_000, start + Duration::from_secs(1));

        assert_eq!(stats1.downloaded_bytes, 1_000_000);
        assert!((stats1.progress_pct - 20.0).abs() < 0.1);
        assert!(stats1.speed_bytes_per_sec > 900_000);
        assert!(stats1.remaining_time_sec > 0);
    }
}
