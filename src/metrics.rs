//! Measures callback arrival intervals, not Vulkan presents.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub const WINDOW: usize = 1024;
const PAUSE: Duration = Duration::from_secs(2);
const PERIOD: Duration = Duration::from_millis(500);

#[derive(Default, Clone, Copy, Debug)]
pub struct Reading {
    pub rate: f64,
    pub low: Option<f64>,
    pub count: usize,
}

pub struct Probe {
    last: Option<(u32, Instant)>,
    samples: VecDeque<Duration>,
    elapsed: Duration,
    ticks: usize,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            last: None,
            samples: VecDeque::with_capacity(WINDOW),
            elapsed: Duration::ZERO,
            ticks: 0,
        }
    }
}

impl Probe {
    pub fn record(&mut self, id: u32, now: Instant, ready: bool) -> Option<Reading> {
        if !ready {
            self.last.take()?;
            return self.reset();
        }
        let Some((prev, time)) = self.last else {
            self.last = Some((id, now));
            return None;
        };
        if id == prev {
            return None;
        }
        self.last = Some((id, now));
        let dt = now.saturating_duration_since(time);
        if id != prev.wrapping_add(1) || dt.is_zero() || dt >= PAUSE {
            return self.reset();
        }
        if self.samples.len() == WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(dt);
        self.elapsed += dt;
        self.ticks += 1;
        if self.elapsed < PERIOD {
            return None;
        }
        let rate = self.ticks as f64 / self.elapsed.as_secs_f64();
        self.ticks = 0;
        self.elapsed = Duration::ZERO;
        let count = self.samples.len();
        // A single slow-tail boundary, not the mean of the slowest 1%.
        let low = (count >= 100).then(|| {
            let mut sorted: Vec<_> = self.samples.iter().copied().collect();
            let (_, boundary, _) = sorted.select_nth_unstable(count - count / 100);
            1.0 / boundary.as_secs_f64()
        });
        Some(Reading { rate, low, count })
    }

    fn reset(&mut self) -> Option<Reading> {
        self.samples.clear();
        self.elapsed = Duration::ZERO;
        self.ticks = 0;
        Some(Reading::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmup_and_time_weighted_rate() {
        let mut p = Probe::default();
        let now = Instant::now();
        p.record(0, now, true);
        p.record(1, now + Duration::from_millis(100), true);
        let r = p.record(2, now + PERIOD, true).unwrap();
        assert_eq!(r.rate, 4.0);
        assert_eq!(r.low, None);
    }

    #[test]
    fn tail_and_eviction() {
        let mut p = Probe::default();
        let mut t = Instant::now();
        let mut r = Reading::default();
        for i in 0..=2100 {
            t += Duration::from_millis(if (1..=10).contains(&i) { 50 } else { 10 });
            if let Some(snapshot) = p.record(i, t, true) {
                r = snapshot;
            }
            if i == 1024 {
                assert_eq!(r.low, Some(20.0));
            }
        }
        assert_eq!(r.count, WINDOW);
        assert_eq!(r.low, Some(100.0));
    }

    #[test]
    fn duplicate_wrap_gap_and_pause() {
        let mut p = Probe::default();
        let t = Instant::now();
        p.record(u32::MAX, t, true);
        p.record(u32::MAX, t + PERIOD / 2, true);
        assert_eq!(p.record(0, t + PERIOD, true).unwrap().rate, 2.0);
        assert_eq!(p.record(2, t + PERIOD * 2, true).unwrap().count, 0);
        assert_eq!(p.record(3, t + PERIOD * 2 + PAUSE, true).unwrap().count, 0);
        assert_eq!(p.record(4, t + PAUSE * 2, false).unwrap().count, 0);
        assert!(p.record(5, t + PAUSE * 3, true).is_none());
    }
}
