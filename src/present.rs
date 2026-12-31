//! Timestamps from the host composition path. No Vulkan queries or RGBA frames.
use crate::metrics::{Probe, Reading, STALE, fresh};
use std::{
    sync::{
        atomic::{
            AtomicU64,
            Ordering::{Acquire, Relaxed, Release},
        },
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};

const CAPACITY: usize = 2048;

#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    pub at: Instant,
    seq: u64,
    extent: (u32, u32),
    generation: u64,
}
pub struct Feed {
    tx: SyncSender<Stamp>,
    calls: AtomicU64,
    skipped: AtomicU64,
    lost: AtomicU64,
    // Only user resets and ring resizing invalidate queued timestamps.
    generation: AtomicU64,
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Counts {
    pub calls: u64,
    pub skipped: u64,
    pub lost: u64,
}
impl Feed {
    pub fn channel() -> (Self, Receiver<Stamp>) {
        let (tx, rx) = sync_channel(CAPACITY);
        (
            Self {
                tx,
                calls: AtomicU64::new(0),
                skipped: AtomicU64::new(0),
                lost: AtomicU64::new(0),
                generation: AtomicU64::new(0),
            },
            rx,
        )
    }
    pub fn reset_to(&self, generation: u64) {
        self.generation.store(generation, Release);
    }
    pub fn counts(&self) -> Counts {
        Counts {
            calls: self.calls.load(Relaxed),
            skipped: self.skipped.load(Relaxed),
            lost: self.lost.load(Relaxed),
        }
    }
    pub fn capture(&self, at: Instant, width: u32, height: u32) {
        let generation = self.generation.load(Acquire);
        let seq = self.calls.fetch_add(1, Relaxed);
        if width == 0 || height == 0 {
            self.skipped.fetch_add(1, Relaxed);
            return;
        }
        if self
            .tx
            .try_send(Stamp {
                at,
                seq,
                extent: (width, height),
                generation,
            })
            .is_err()
        {
            self.lost.fetch_add(1, Relaxed);
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    pub reading: Reading,
    pub feedback: crate::feedback::Feedback,
    pub last: Option<Instant>,
    pub extent: (u32, u32),
    pub processed: u64,
    pub discarded: u64,
    pub breaks: u64,
    pub lag_ms: f64,
    pub generation: u64,
}
#[derive(Default)]
pub struct Clock {
    pub feedback: Option<crate::feedback::Reader>,
    probe: Probe,
    prev: Option<Stamp>,
    pub report: Report,
}
impl Clock {
    pub fn align(&mut self, generation: u64, script: Reading) {
        if self.report.generation != generation || self.report.reading.window != script.window {
            self.probe = Probe::default();
            self.prev = None;
            self.report.last = None;
            self.report.reading = Reading::default();
            self.report.generation = generation;
        }
        self.probe.configure(script.window, script.mean);
        self.report.reading = self.probe.current();
    }
    pub fn drain(&mut self, rx: &Receiver<Stamp>, now: Instant) {
        for sample in rx.try_iter().take(CAPACITY) {
            if sample.generation != self.report.generation {
                self.report.discarded += 1;
                continue;
            }
            if let Some(prev) = self.prev
                && (sample.seq != prev.seq.wrapping_add(1)
                    || sample.at <= prev.at
                    || sample.extent != prev.extent
                    || sample.at.saturating_duration_since(prev.at) >= STALE)
            {
                self.report.breaks += 1;
                self.probe.break_stream();
            }
            self.prev = Some(sample);
            self.report.last = Some(sample.at);
            self.report.extent = sample.extent;
            self.report.processed += 1;
            self.report.lag_ms = now.saturating_duration_since(sample.at).as_secs_f64() * 1000.;
            self.probe
                .record_host(sample.seq as u32, sample.at, true, 0.);
        }
        self.report.reading = self.probe.current();
    }
    pub fn detail(&self, at: Instant) -> Detail {
        let mut times: Vec<_> = self
            .probe
            .recent()
            .timings()
            .filter(|(t, _)| at.saturating_duration_since(*t) < Duration::from_secs(6))
            .collect();
        times.sort_unstable_by_key(|x| x.1);
        let n = times.len();
        let percentile = |p: usize| {
            if n == 0 {
                0.
            } else {
                times[(n * p).div_ceil(100) - 1].1.as_secs_f64() * 1000.
            }
        };
        let mut peaks = String::new();
        for (t, d) in times.iter().rev().take(5) {
            use std::fmt::Write;
            let _ = write!(
                &mut peaks,
                "{:.2}@{},",
                d.as_secs_f64() * 1000.,
                at.saturating_duration_since(*t).as_millis()
            );
        }
        Detail {
            n,
            p50: percentile(50),
            p95: percentile(95),
            p99: percentile(99),
            over33: times.iter().filter(|(_, d)| d.as_micros() >= 33334).count(),
            over50: times.iter().filter(|(_, d)| d.as_millis() >= 50).count(),
            peaks,
        }
    }
}
#[derive(Default, Debug)]
pub struct Detail {
    pub n: usize,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub over33: usize,
    pub over50: usize,
    pub peaks: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Choice {
    pub source: &'static str,
    pub reason: &'static str,
    pub value: Reading,
    pub shown: Option<u32>,
}
pub fn choose(now: Instant, script: Reading, report: Report, generation: u64) -> Choice {
    let r = report.reading;
    // Focus and script readiness are not proof that rendering stopped.
    let reason = if report.generation != generation {
        "reset"
    } else if report.last.is_none() {
        "no_present"
    } else if !fresh(now, report.last) {
        "present_stale"
    } else if !fresh(now, r.rate_at) || r.rate <= 0. {
        "warming"
    } else {
        return Choice {
            source: "present",
            reason: "active",
            value: r,
            shown: report.feedback.fps(now),
        };
    };
    // Fallback only when no valid present stream was observed in this session.
    // A ticking script must not keep a stopped renderer looking live.
    if report.generation == generation
        && report.last.is_none()
        && !script.paused
        && fresh(now, script.rate_at)
        && script.rate > 0.
    {
        Choice {
            source: "script",
            reason,
            value: script,
            shown: None,
        }
    } else {
        Choice {
            source: "none",
            reason,
            value: Reading::default(),
            shown: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_and_fallback_never_mix() {
        let t = Instant::now();
        let mut c = Clock::default();
        let (feed, rx) = Feed::channel();
        let mut script = Reading {
            rate: 40.,
            rate_at: Some(t),
            low: Some(19.),
            low_at: Some(t),
            ..Reading::default()
        };
        c.align(1, script);
        feed.reset_to(1);
        assert_eq!(choose(t, script, c.report, 1).source, "script");
        for i in 0..=120 {
            feed.capture(t + Duration::from_millis(i * 20), 3840, 2160);
        }
        let now = t + Duration::from_millis(2400);
        c.drain(&rx, now);
        let choice = choose(now, script, c.report, 1);
        assert_eq!(choice.source, "present");
        assert_eq!(choice.value.low, Some(50.));
        assert_eq!(choice.value.rate, 50.);
        script.rate_at = Some(now + STALE);
        let back = choose(now + STALE, script, c.report, 1);
        assert_eq!(
            (back.source, back.reason, back.value.low),
            ("none", "present_stale", None)
        );
        script.stats.resets = 1;
        c.align(2, script);
        assert_eq!(c.report.reading.count, 0);
        assert_eq!(c.report.reading.low, None);
    }
    #[test]
    fn queue_overflow_epoch_resize() {
        let t = Instant::now();
        let (f, rx) = Feed::channel();
        let mut c = Clock::default();
        c.align(1, Reading::default());
        f.capture(t, 0, 1);
        f.reset_to(1);
        for i in 0..CAPACITY + 2 {
            f.capture(t + Duration::from_millis(i as u64), 1, 1);
        }
        let now = t + Duration::from_secs(3);
        c.drain(&rx, now);
        assert_eq!(f.counts().lost, 2);
        assert_eq!(f.counts().skipped, 1);
        let before = c.report.reading.stats.accepted;
        f.capture(now, 1, 1);
        f.capture(now + Duration::from_millis(15), 2, 1);
        c.drain(&rx, now);
        assert_eq!(c.report.breaks, 2);
        assert_eq!(c.report.reading.stats.accepted, before);
        f.capture(now, 2, 1);
        c.align(2, Reading::default());
        c.drain(&rx, now);
        assert_eq!(c.report.discarded, 1);
    }
    #[test]
    fn genuine_stall_and_detail() {
        let t = Instant::now();
        let (f, rx) = Feed::channel();
        let mut c = Clock::default();
        c.align(1, Reading::default());
        f.reset_to(1);
        f.capture(t, 1, 1);
        f.capture(t + Duration::from_millis(75), 1, 1);
        c.drain(&rx, t + Duration::from_millis(76));
        let d = c.detail(t + Duration::from_millis(80));
        assert_eq!(d.over50, 1);
        assert_eq!(d.peaks, "75.00@5,");
    }
}
