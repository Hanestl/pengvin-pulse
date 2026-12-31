//! Callback intervals are not Vulkan presents. Never invent intervals for missed IDs.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
pub const WINDOW: usize = 1024;
const MAX_WINDOW: usize = 10_000;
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

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub rate: f64,
    pub rate_at: Option<Instant>,
    pub low_at: Option<Instant>,
    pub six: Comparison,
    pub host: Comparison,
    pub draw: Comparison,
    pub epoch: u64,
    pub id_rate: f64,
    pub pre_rate: Option<f64>,
    pub coverage: Option<f64>,
    pub low: Option<f64>,
    pub count: usize,
    pub window: usize,
    pub mean: bool,
    pub stats: Stats,
    pub paused: bool,
    pub background: bool,
}
impl Default for Reading {
    fn default() -> Self {
        Self {
            rate: 0.,
            rate_at: None,
            low_at: None,
            six: Comparison::default(),
            host: Comparison::default(),
            draw: Comparison::default(),
            epoch: 0,
            id_rate: 0.,
            pre_rate: None,
            coverage: None,
            low: None,
            count: 0,
            window: WINDOW,
            mean: false,
            stats: Stats::default(),
            paused: false,
            background: false,
        }
    }
}
// Count usable intervals in the last N forward ID positions. A gap costs
// its full span, but never produces synthetic frame times or an O(gap) loop.
#[derive(Default)]
struct Coverage {
    end: u64,
    valid: VecDeque<u64>,
}
impl Coverage {
    fn push(&mut self, span: u32, valid: bool, n: usize) -> f64 {
        self.end += u64::from(span);
        let start = self.end.saturating_sub(n as u64);
        while self.valid.front().is_some_and(|i| *i <= start) {
            self.valid.pop_front();
        }
        if valid {
            self.valid.push_back(self.end);
        }
        100. * self.valid.len() as f64 / (self.end - start) as f64
    }
}

// Only partition the slow tail; neither calculation needs a full sort.
fn one_percent_low(values: &mut [Duration], mean: bool) -> Option<f64> {
    let n = values.len();
    if n < 100 {
        return None;
    }
    let count = if mean { n.div_ceil(100) } else { n / 100 };
    let (_, boundary, slower) = values.select_nth_unstable(n - count);
    let seconds = if mean {
        (*boundary + slower.iter().copied().sum::<Duration>()).as_secs_f64() / count as f64
    } else {
        boundary.as_secs_f64()
    };
    Some(1. / seconds)
}
// Diagnostic only. Keep the six-second clock separate from the user ring.
#[derive(Default, Clone, Copy, Debug)]
pub struct Comparison {
    pub n: usize,
    pub mean: Option<f64>,
    pub boundary: Option<f64>,
    pub max_ms: f64,
    pub rate: Option<f64>,
}
#[derive(Default)]
pub(crate) struct Recent {
    queue: VecDeque<(Instant, Duration)>,
}
impl Recent {
    pub fn add(&mut self, now: Instant, dt: Duration) {
        if self.queue.len() == MAX_WINDOW {
            self.queue.pop_front();
        }
        self.queue.push_back((now, dt));
    }
    pub fn timings(&self) -> impl Iterator<Item = (Instant, Duration)> + '_ {
        self.queue.iter().copied()
    }
    pub fn snapshot(&mut self, now: Instant, scratch: &mut Vec<Duration>) -> Comparison {
        while self
            .queue
            .front()
            .is_some_and(|(t, _)| now.saturating_duration_since(*t) >= Duration::from_secs(6))
        {
            self.queue.pop_front();
        }
        scratch.clear();
        scratch.extend(self.queue.iter().map(|p| p.1));
        let total = scratch.iter().copied().sum::<Duration>().as_secs_f64();
        Comparison {
            n: scratch.len(),
            rate: (total > 0.).then(|| scratch.len() as f64 / total),
            mean: one_percent_low(scratch, true),
            boundary: one_percent_low(scratch, false),
            max_ms: scratch.iter().max().map_or(0., |d| d.as_secs_f64() * 1000.),
        }
    }
}
pub struct Probe {
    recent: Recent,
    host_recent: Recent,
    last_valid: Option<Instant>,
    last: Option<(u32, Instant)>,
    last_ready: Option<Instant>,
    samples: VecDeque<Duration>,
    scratch: Vec<Duration>,
    coverage: Coverage,
    elapsed: Duration,
    ticks: usize,
    advances: u64,
    reading: Reading,
}
impl Default for Probe {
    fn default() -> Self {
        Self {
            recent: Recent::default(),
            host_recent: Recent::default(),
            last_valid: None,
            last: None,
            last_ready: None,
            samples: VecDeque::with_capacity(WINDOW),
            scratch: Vec::with_capacity(WINDOW),
            coverage: Coverage::default(),
            elapsed: Duration::ZERO,
            ticks: 0,
            advances: 0,
            reading: Reading::default(),
        }
    }
}
impl Probe {
    fn clear(&mut self, reason: &'static str) {
        let previous = self.reading;
        self.recent.queue.clear();
        self.last_valid = None;
        self.samples.clear();
        self.coverage = Coverage::default();
        self.last = None;
        self.last_ready = None;
        self.reset_block();
        self.reading = Reading {
            window: previous.window,
            epoch: self.reading.epoch,
            mean: previous.mean,
            stats: Stats {
                resets: previous.stats.resets + 1,
                reason: Some(reason),
                ..Stats::default()
            },
            ..Reading::default()
        };
    }
    fn reset_block(&mut self) {
        self.elapsed = Duration::ZERO;
        self.ticks = 0;
        self.advances = 0;
        // The HUD expires the previous reading independently of new callbacks.
        self.recent.queue.clear();
        self.reading.epoch = self.reading.epoch.wrapping_add(1);
        self.host_recent.queue.clear();
        self.reading.host = Comparison::default();
        self.reading.six = Comparison::default();
        self.reading.id_rate = 0.;
    }
    pub fn recent(&self) -> &Recent {
        &self.recent
    }
    pub fn current(&self) -> Reading {
        self.reading
    }
    pub fn break_stream(&mut self) {
        self.last = None;
        self.last_ready = None;
        self.reset_block();
        self.reading.rate_at = None;
        self.reading.low_at = None;
        self.reading.rate = 0.;
    }
    pub fn manual(&mut self) -> Reading {
        self.clear("manual");
        self.reading
    }
    pub fn configure(&mut self, window: usize, mean: bool) {
        let n = window.clamp(100, MAX_WINDOW);
        if n != self.reading.window {
            if self.last_ready.is_some() {
                self.clear("window");
            }
            self.reading.window = n;
        }
        if mean != self.reading.mean {
            self.reading.mean = mean;
            self.refresh_lows();
        }
    }
    fn refresh_lows(&mut self) {
        self.scratch.clear();
        self.scratch.extend(self.samples.iter().copied());
        self.reading.low_at = self.last_valid;
        self.reading.low = one_percent_low(&mut self.scratch, self.reading.mean);
    }
    pub fn background(&mut self) -> Option<Reading> {
        if self.reading.background {
            return None;
        }
        self.reading.background = true;
        self.reading.paused = true;
        self.last = None;
        self.reset_block();
        Some(self.reading)
    }
    #[cfg(test)]
    fn record(&mut self, id: u32, now: Instant, ready: bool) -> Option<Reading> {
        self.record_host(id, now, ready, 0.)
    }
    pub fn record_host(
        &mut self,
        id: u32,
        now: Instant,
        ready: bool,
        host_dt: f64,
    ) -> Option<Reading> {
        if self.reading.background {
            // A focus change is not a game stall. Resume with a fresh baseline,
            // even after a long absence, preserving the last foreground ring.
            self.reading.background = false;
            self.reading.paused = false;
            self.last_ready = Some(now);
        }
        if !ready {
            if self.reading.paused {
                return None;
            }
            self.reading.paused = true;
            self.reading.stats.unready += 1;
            self.last = None;
            self.reset_block();
            return Some(self.reading);
        }
        if self
            .last_ready
            .is_some_and(|t| now.saturating_duration_since(t) >= BREAK)
        {
            self.clear("idle10s");
        }
        self.reading.paused = false;
        self.last_ready = Some(now);
        let Some((prev, then)) = self.last else {
            self.last = Some((id, now));
            return Some(self.reading);
        };
        let span = id.wrapping_sub(prev);
        if span == 0 {
            self.reading.stats.duplicates += 1;
            return Some(self.reading);
        }
        self.last = Some((id, now));
        if span > i32::MAX as u32 {
            self.reading.stats.backwards += 1;
            self.reset_block();
            return Some(self.reading);
        }
        let dt = now.saturating_duration_since(then);
        let valid = span == 1 && !dt.is_zero();
        self.reading.coverage = Some(self.coverage.push(span, valid, self.reading.window));
        if span > 1 {
            self.reading.stats.gaps += 1;
            self.reading.stats.missed += u64::from(span - 1);
        }
        if dt.is_zero() {
            self.reading.stats.invalid += 1;
            return Some(self.reading);
        }
        if valid {
            self.last_valid = Some(now);
            self.recent.add(now, dt);
            if let Ok(delta) = Duration::try_from_secs_f64(host_dt)
                && !delta.is_zero()
                && delta < BREAK
            {
                self.host_recent.add(now, delta);
            }
            self.reading.stats.accepted += 1;
            if self.samples.len() == self.reading.window {
                self.samples.pop_front();
            }
            self.samples.push_back(dt);
            self.reading.count = self.samples.len();
        }
        // Both rates include wall time across gaps. Only the diagnostic ID rate
        // counts missing identifiers; neither rate claims to be actual presentation.
        self.elapsed += dt;
        self.ticks += 1;
        self.advances += u64::from(span);
        if self.elapsed < PERIOD {
            return (!valid).then_some(self.reading);
        }
        self.reading.rate_at = Some(now);
        self.reading.six = self.recent.snapshot(now, &mut self.scratch);
        self.reading.host = self.host_recent.snapshot(now, &mut self.scratch);
        self.reading.rate = self.ticks as f64 / self.elapsed.as_secs_f64();
        self.reading.id_rate = self.advances as f64 / self.elapsed.as_secs_f64();
        self.elapsed = Duration::ZERO;
        self.ticks = 0;
        self.advances = 0;
        self.refresh_lows();
        Some(self.reading)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_second_boundary_and_no_gap_fabrication() {
        let t = Instant::now();
        let mut recent = Recent::default();
        let mut scratch = Vec::new();
        for i in 0..=600 {
            recent.add(t + Duration::from_millis(i * 10), Duration::from_millis(10));
        }
        let x = recent.snapshot(t + Duration::from_secs(6), &mut scratch);
        assert_eq!(x.n, 600);
        assert_eq!(x.mean, Some(100.));
        assert_eq!(x.boundary, x.mean);
        let mut p = Probe::default();
        p.record(1, t, true);
        p.record(2, t + PERIOD, true);
        let r = p.record(100, t + PERIOD * 2, true).unwrap();
        assert_eq!(r.low_at, Some(t + PERIOD));
        assert_eq!(r.six.n, 1);
    }
    #[test]
    fn background_is_not_a_stall() {
        let mut p = Probe::default();
        let t = Instant::now();
        p.record(1, t, true);
        p.record(2, t + PERIOD, true);
        assert!(p.background().unwrap().paused);
        assert!(p.background().is_none());
        let resumed = p.record(5000, t + BREAK * 4, true).unwrap();
        assert!(!resumed.paused && !resumed.background);
        assert_eq!(resumed.count, 1);
        let r = p.record(5001, t + BREAK * 4 + PERIOD, true).unwrap();
        assert_eq!(
            (r.count, r.stats.gaps, r.stats.resets, r.rate),
            (2, 0, 0, 2.)
        );
    }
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
    fn one_percent_and_eviction() {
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
        assert!(r.coverage.unwrap() < 100.);
        assert!((r.low.unwrap() - 58.).abs() < 0.01);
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
        assert_eq!(gap.coverage, Some(25.));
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
        assert!(m.coverage.is_none());
    }

    #[test]
    fn skipped_ids_keep_elapsed_time() {
        let mut p = Probe::default();
        let t = Instant::now();
        p.record(0, t, true);
        p.record(1, t + Duration::from_millis(100), true);
        let x = p.record(5, t + PERIOD, true).unwrap();
        assert_eq!((x.rate, x.id_rate, x.count), (4., 10., 1));
        assert_eq!(x.coverage, Some(20.));
        assert_eq!(x.six.n, 1);
    }
    #[test]
    fn coverage_ages_out_in_id_space() {
        let mut c = Coverage::default();
        assert_eq!(c.push(50000, false, 4), 0.);
        for i in 1..=4 {
            assert_eq!(c.push(1, true, 4), i as f64 * 25.);
        }
        assert_eq!(c.push(2, false, 4), 50.);
    }
    #[test]
    fn selection_matches_sorted_reference() {
        for size in [99usize, 100, 101, 512, 1024, 9999, 10000] {
            let data: Vec<_> = (0..size)
                .map(|i| Duration::from_micros((1 + (i * 137) % 617) as u64))
                .collect();
            let mut sorted = data.clone();
            sorted.sort_unstable();
            for mean in [true, false] {
                let expected = if size < 100 {
                    None
                } else if mean {
                    let k = size.div_ceil(100);
                    Some(
                        k as f64
                            / sorted[size - k..]
                                .iter()
                                .copied()
                                .sum::<Duration>()
                                .as_secs_f64(),
                    )
                } else {
                    Some(1. / sorted[size - size / 100].as_secs_f64())
                };
                let got = one_percent_low(&mut data.clone(), mean);
                assert_eq!(
                    got.map(|x| (x * 10.).round()),
                    expected.map(|x| (x * 10.).round())
                );
            }
        }
    }
    #[test]
    fn host_deltas_use_only_paired_intervals() {
        let mut p = Probe::default();
        let t = Instant::now();
        for i in 0..=150 {
            p.record_host(i, t + Duration::from_millis(i as u64 * 20), true, 0.016);
        }
        assert_eq!(p.reading.host.rate, Some(62.5));
        assert_eq!(p.reading.six.rate, Some(50.));
        let r = p
            .record_host(155, t + Duration::from_millis(3500), true, 0.5)
            .unwrap();
        assert_eq!(r.host.n, 150);
        assert_eq!(r.host.mean, Some(62.5));
        let old = r.epoch;
        assert_ne!(p.background().unwrap().epoch, old);
        assert_eq!(p.reading.host.n, 0);
    }
    #[test]
    fn algorithms_and_thresholds() {
        let mut v = vec![Duration::from_millis(10); 101];
        v[100] = Duration::from_millis(30);
        assert_eq!(one_percent_low(&mut v[..99], true), None);
        assert_eq!(one_percent_low(&mut v, true), Some(50.));
        assert!((one_percent_low(&mut v, false).unwrap() - 100. / 3.).abs() < 1e-8);
    }
    #[test]
    fn setting_changes() {
        let mut p = Probe::default();
        let t = Instant::now();
        p.configure(512, false);
        for i in 0..=600 {
            p.record(i, t + Duration::from_millis(i as u64 * 10), true);
        }
        p.configure(512, true);
        assert_eq!(p.reading.count, 512);
        assert!(p.reading.mean);
        assert_eq!(p.reading.low, Some(100.));
        p.configure(2048, true);
        assert_eq!(p.reading.count, 0);
        assert_eq!(p.reading.stats.reason, Some("window"));
        assert_eq!(p.manual().window, 2048);
    }
}
