use std::time::{Duration, Instant};

/// Throttles RMS readings to at most `max_hz`.
pub struct LevelMeter {
    period: Duration,
    last: Option<Instant>,
    sum_sq: f64,
    count: usize,
}

impl LevelMeter {
    pub fn new(max_hz: u32) -> LevelMeter {
        LevelMeter { period: Duration::from_secs(1) / max_hz.max(1), last: None, sum_sq: 0.0, count: 0 }
    }

    /// Returns the RMS of everything fed since the last emission, if an emission is due.
    pub fn feed(&mut self, samples: &[f32], now: Instant) -> Option<f32> {
        self.sum_sq += samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>();
        self.count += samples.len();
        if self.count == 0 || self.last.is_some_and(|last| now.duration_since(last) < self.period) {
            return None;
        }
        let rms = (self.sum_sq / self.count as f64).sqrt() as f32;
        self.last = Some(now);
        self.sum_sq = 0.0;
        self.count = 0;
        Some(rms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_throttle_at_most_30_hz() {
        let mut meter = LevelMeter::new(30);
        let t0 = Instant::now();
        let block = [0.5f32; 160];
        let emitted: Vec<Instant> = (0..1_000)
            .map(|i| t0 + Duration::from_millis(i))
            .filter(|&now| meter.feed(&block, now).is_some())
            .collect();
        assert!(emitted.len() <= 31 && emitted.len() >= 29, "{} emissions in 1 s", emitted.len());
        assert!(emitted.windows(2).all(|w| w[1] - w[0] >= Duration::from_secs(1) / 30));
    }

    #[test]
    fn level_rms_covers_everything_since_last_emission() {
        let mut meter = LevelMeter::new(30);
        let t0 = Instant::now();
        assert_eq!(meter.feed(&[1.0; 10], t0), Some(1.0));
        assert_eq!(meter.feed(&[0.0; 10], t0 + Duration::from_millis(10)), None);
        let rms = meter.feed(&[1.0; 10], t0 + Duration::from_millis(40)).unwrap();
        assert!((rms - 0.5f32.sqrt()).abs() < 1e-6);
    }
}
