//! Callback intervals are not Vulkan presents. Never invent intervals for missed IDs.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
pub const WINDOW: usize = 1024;
const PERIOD: Duration = Duration::from_millis(500);
const BREAK: Duration = Duration::from_secs(10);

#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub accepted: u64,
    pub missed: u64,
    pub gaps: u64,
    pub duplicates: u64,
    pub unready: u64,
    pub backwards: u64,
    pub invalid: u64,
    pub resets: u64,
    pub reason: Option<&'static str>,
}
impl Stats {
    pub fn coverage(self) -> Option<f64> {
        let total = self.accepted + self.gaps + self.missed + self.invalid;
        (total > 0).then(|| 100. * self.accepted as f64 / total as f64)
    }
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Reading {
    pub rate: f64,
    pub low: Option<f64>,
    pub tail: Option<f64>,
    pub count: usize,
    pub stats: Stats,
    pub paused: bool,
}
pub struct Probe {
    last: Option<(u32, Instant)>,
    last_ready: Option<Instant>,
    samples: VecDeque<Duration>,
    scratch: Vec<Duration>,
    elapsed: Duration,
    ticks: usize,
    reading: Reading,
}
impl Default for Probe {
    fn default() -> Self {
        Self {
            last: None,
            last_ready: None,
            samples: VecDeque::with_capacity(WINDOW),
            scratch: Vec::with_capacity(WINDOW),
            elapsed: Duration::ZERO,
            ticks: 0,
            reading: Reading::default(),
        }
    }
}
impl Probe {
    fn clear(&mut self, reason: &'static str) {
        let resets = self.reading.stats.resets + 1;
        self.samples.clear();
        self.elapsed = Duration::ZERO;
        self.ticks = 0;
        self.last = None;
        self.last_ready = None;
        self.reading = Reading {
            stats: Stats {
                resets,
                reason: Some(reason),
                ..Stats::default()
            },
            ..Reading::default()
        };
    }
    pub fn manual(&mut self) -> Reading {
        self.clear("manual");
        self.reading
    }
    pub fn record(&mut self, id: u32, now: Instant, ready: bool) -> Option<Reading> {
        if !ready {
            if self.reading.paused {
                return None;
            }
            self.reading.paused = true;
            self.reading.stats.unready += 1;
            self.last = None;
            self.elapsed = Duration::ZERO;
            self.ticks = 0;
            self.reading.rate = 0.;
            return Some(self.reading);
        }
        let interrupted = self
            .last_ready
            .is_some_and(|t| now.saturating_duration_since(t) >= BREAK);
        if interrupted {
            self.clear("idle10s");
        }
        let resumed = self.reading.paused;
        self.reading.paused = false;
        self.last_ready = Some(now);
        let Some((prev, then)) = self.last else {
            self.last = Some((id, now));
            return (resumed || interrupted).then_some(self.reading);
        };
        let delta = id.wrapping_sub(prev);
        let stats = &mut self.reading.stats;
        if delta == 0 {
            stats.duplicates += 1;
            return Some(self.reading);
        }
        self.last = Some((id, now));
        if delta > i32::MAX as u32 {
            stats.backwards += 1;
            return Some(self.reading);
        }
        if delta > 1 {
            stats.gaps += 1;
            stats.missed += u64::from(delta - 1);
            return Some(self.reading);
        }
        let dt = now.saturating_duration_since(then);
        if dt.is_zero() {
            stats.invalid += 1;
            return Some(self.reading);
        }
        stats.accepted += 1;
        if self.samples.len() == WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(dt);
        self.reading.count = self.samples.len();
        self.elapsed += dt;
        self.ticks += 1;
        if self.elapsed < PERIOD {
            return None;
        }
        self.reading.rate = self.ticks as f64 / self.elapsed.as_secs_f64();
        self.elapsed = Duration::ZERO;
        self.ticks = 0;
        self.scratch.clear();
        self.scratch.extend(self.samples.iter().copied());
        self.scratch.sort_unstable();
        let count = self.samples.len();
        let boundary = |divisor| {
            (count >= divisor).then(|| 1.0 / self.scratch[count - count / divisor].as_secs_f64())
        };
        self.reading.low = boundary(100usize);
        self.reading.tail = boundary(1000usize);
        Some(self.reading)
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
    fn minute_of_intermittent_gaps_fills_window() {
        let mut p = Probe::default();
        let t = Instant::now();
        let mut r = Reading::default();
        for i in 0..=3480 {
            if i % 81 == 7 || i % 81 == 8 {
                continue;
            }
            if let Some(x) = p.record(
                i,
                t + Duration::from_nanos(i as u64 * 17_241_379),
                i % 139 != 12,
            ) {
                r = x;
            }
            if i >= 1200 {
                assert_eq!(r.count, WINDOW);
            }
        }
        assert_eq!(r.stats.resets, 0);
        assert!(r.stats.unready > 0);
        assert!(r.stats.gaps > 0);
        assert!(r.stats.coverage().unwrap() < 100.);
        assert!((r.tail.unwrap() - 58.).abs() < 0.01);
    }
    #[test]
    fn discontinuities_keep_samples_and_report_reasons() {
        let mut p = Probe::default();
        let t = Instant::now();
        p.record(u32::MAX, t, true);
        p.record(u32::MAX, t + PERIOD / 2, true);
        assert_eq!(p.record(0, t + PERIOD, true).unwrap().rate, 2.0);
        let gap = p.record(3, t + PERIOD * 2, true).unwrap();
        assert_eq!(gap.count, 1);
        assert_eq!(gap.stats.missed, 2);
        assert_eq!(gap.stats.coverage(), Some(25.));
        assert_eq!(
            p.record(2, t + PERIOD * 3, true).unwrap().stats.backwards,
            1
        );
        assert_eq!(p.record(3, t + PERIOD * 3, true).unwrap().stats.invalid, 1);
        assert_eq!(p.record(4, t + PERIOD * 4, false).unwrap().count, 1);
        assert_eq!(p.record(5, t + PERIOD * 5, true).unwrap().count, 1);
        assert_eq!(p.record(6, t + PERIOD * 10, true).unwrap().count, 2);
        let pause = p.record(7, t + PERIOD * 10 + BREAK, true).unwrap();
        assert_eq!(pause.count, 0);
        assert_eq!(pause.stats.reason, Some("idle10s"));
        let m = p.manual();
        assert_eq!(m.stats.resets, 2);
        assert_eq!(m.stats.reason, Some("manual"));
        assert!(m.stats.coverage().is_none());
    }
}
