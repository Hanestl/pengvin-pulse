//! One bounded local log writer, owned by the mod worker. No file I/O on render callbacks.
use crate::{
    metrics::Reading,
    present::{Choice, Clock, Counts, Detail, Report, STALE, choose},
};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
const LIMIT: u64 = 512 * 1024;
fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
struct Sample {
    at: Instant,
    script: Reading,
    report: Report,
    counts: Counts,
    visible: bool,
    choice: Choice,
}
impl Sample {
    fn new(
        at: Instant,
        script: Reading,
        report: Report,
        generation: u64,
        counts: Counts,
        visible: bool,
    ) -> Self {
        Self {
            at,
            script,
            report,
            counts,
            visible,
            choice: choose(at, script, report, generation),
        }
    }
}
#[derive(Clone, Copy)]
pub struct Paint {
    at: Instant,
    source: &'static str,
    reading: Reading,
    shown: Option<u32>,
}
impl Paint {
    pub fn from_choice(at: Instant, c: Choice) -> Self {
        Self {
            at,
            source: c.source,
            reading: c.value,
            shown: c.shown,
        }
    }
}
pub struct Session {
    pub paint: Option<Paint>,
    dir: PathBuf,
    session: u128,
    start: Instant,
    last: Option<Instant>,
    last_point: Option<Instant>,
    last_key: Option<(&'static str, &'static str, u64, u64)>,
    history: String,
    errors: u64,
    seq: u64,
}
fn value(v: Option<f64>) -> String {
    v.map_or_else(|| "-".into(), |n| format!("{n:.2}"))
}
impl Session {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            start: Instant::now(),
            paint: None,
            session: unix_ms(),
            last: None,
            last_point: None,
            last_key: None,
            history: String::new(),
            errors: 0,
            seq: 0,
        }
    }
    pub fn disable(&mut self) {
        self.last = None;
        self.last_key = None;
        self.history.clear();
        self.last_point = None;
    }
    pub fn exit(
        &mut self,
        at: Instant,
        r: Reading,
        report: Report,
        generation: u64,
        counts: Counts,
        visible: bool,
    ) {
        let sample = Sample::new(at, r, report, generation, counts, visible);
        self.emit("focus_out", sample, None);
    }
    pub fn update(
        &mut self,
        now: Instant,
        r: Reading,
        clock: &Clock,
        counts: Counts,
        visible: bool,
        stop: bool,
    ) {
        let p = clock.report;
        let sample = Sample::new(now, r, p, p.generation, counts, visible);
        let c = sample.choice;
        let key = (c.source, c.reason, p.generation, p.breaks);
        let elapsed = self
            .last
            .map(|t| now.saturating_duration_since(t))
            .unwrap_or_default();
        if self
            .last_point
            .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(500))
        {
            use std::fmt::Write;
            let rate = c.value.rate;
            let low = value(c.value.low);
            if self.history.len() < 600 {
                let _ = write!(
                    self.history,
                    "{}:{}:{rate:.1}:{low}:{},",
                    now.saturating_duration_since(self.start).as_millis(),
                    c.source,
                    c.shown
                        .map_or_else(|| "-".to_string(), |fps| fps.to_string())
                );
            }
            self.last_point = Some(now);
        }
        let event = if stop {
            "shutdown"
        } else if self.last.is_none() {
            "start"
        } else if self.last_key != Some(key) && elapsed >= Duration::from_millis(200) {
            "transition"
        } else if elapsed >= Duration::from_secs(5) {
            "sample"
        } else {
            return;
        };
        self.last_key = Some(key);
        let detail = clock.detail(now);
        self.emit(event, sample, Some(detail));
    }
    fn emit(&mut self, event: &str, s: Sample, detail: Option<Detail>) {
        use std::fmt::Write;
        let now = s.at;
        let wall = unix_ms();
        self.seq += 1;
        let age = |at: Option<Instant>| {
            at.map_or_else(
                || "-".into(),
                |v| now.saturating_duration_since(v).as_millis().to_string(),
            )
        };
        let p = s.report;
        let r = p.reading;
        let a = s.script;
        let st = a.stats;
        let c = s.choice;
        let v = c.value;
        let q = s.counts;
        let hud_low = value(v.low.filter(|_| {
            v.low_at
                .is_some_and(|t| now.saturating_duration_since(t) < STALE)
        }));
        let mut line = format!(
            "{} v={} session={} seq={} event={} t_ms={} delay_ms={} source={} reason={} visible={} hud_rate={:.2} hud_low={} window={} mean={} paused={} background={} generation={} errors={}",
            wall / 1000,
            env!("CARGO_PKG_VERSION"),
            self.session,
            self.seq,
            event,
            now.saturating_duration_since(self.start).as_millis(),
            now.elapsed().as_millis(),
            c.source,
            c.reason,
            s.visible,
            v.rate,
            hud_low,
            a.window,
            a.mean,
            a.paused,
            a.background,
            p.generation,
            self.errors
        );
        let _ = write!(
            line,
            " calls={} skipped={} queue_lost={} discarded={} processed={} breaks={} extent={}x{} batch_lag_ms={:.2} last_present_ms={} present_n={} present_rate={:.2} present_low={} present_age_ms={} present_total={} present_resets={}",
            q.calls,
            q.skipped,
            q.lost,
            p.discarded,
            p.processed,
            p.breaks,
            p.extent.0,
            p.extent.1,
            p.lag_ms,
            age(p.last),
            r.count,
            r.rate,
            value(r.low),
            age(r.rate_at),
            r.stats.accepted,
            r.stats.resets
        );
        let _ = write!(
            line,
            " ring={} tick={:.2} ring_low={} coverage={} id_rate={:.2} pre={} accepted={} gaps={} missed={} duplicate={} backwards={} invalid={} unready={} resets={} last={} rate_age_ms={} low_age_ms={}",
            a.count,
            a.rate,
            value(a.low),
            value(a.coverage),
            a.id_rate,
            value(a.pre_rate),
            st.accepted,
            st.gaps,
            st.missed,
            st.duplicates,
            st.backwards,
            st.invalid,
            st.unready,
            st.resets,
            st.reason.unwrap_or("none"),
            age(a.rate_at),
            age(a.low_at)
        );
        let fb = p.feedback;
        let _ = write!(
            line,
            " feedback={} flags={} fb_frames={} fb_generated={} fb_confirmed={} fb_ms={:.2} fb_age_ms={} fb_resets={} shown={}",
            fb.status,
            fb.flags,
            fb.frames,
            fb.generated,
            fb.confirmed,
            fb.span_ns as f64 / 1e6,
            age(fb.at),
            fb.resets,
            value(c.shown.map(f64::from))
        );
        if let Some(last) = self.paint {
            let _ = write!(line, " draw_shown={}", value(last.shown.map(f64::from)));
            let (rate, low) = crate::hud::numbers(last.reading, last.at);
            let _ = write!(
                line,
                " draw_source={} draw_value={} draw_low={} draw_age_ms={}",
                last.source,
                rate,
                low,
                age(Some(last.at))
            );
        } else {
            line.push_str(" draw_source=none");
        }
        for (tag, x) in [
            ("perf6", fb.timing),
            ("present6", r.six),
            ("six", a.six),
            ("host", a.host),
            ("draw", a.draw),
        ] {
            let _ = write!(
                line,
                " {tag}_n={} {tag}_rate={} {tag}_mean={} {tag}_p99={} {tag}_max_ms={:.2}",
                x.n,
                value(x.rate),
                value(x.mean),
                value(x.boundary),
                x.max_ms
            );
        }
        if let Some(d) = detail {
            let _ = write!(
                line,
                " timing_n={} p50_ms={:.2} p95_ms={:.2} p99_ms={:.2} over33={} over50={} peaks_ms_at_age={}",
                d.n, d.p50, d.p95, d.p99, d.over33, d.over50, d.peaks
            );
        }
        let _ = writeln!(line, " timeline={}", self.history);
        self.history.clear();
        self.last = Some(now);
        if let Err(e) = rotate(&self.dir, line.as_bytes(), LIMIT) {
            self.errors += 1;
            if self.errors == 1 {
                eprintln!("Pulse: 无法写入本地诊断日志 ({:?})", e.kind());
            }
        }
    }
}
fn rotate(dir: &Path, line: &[u8], cap: u64) -> io::Result<()> {
    if !dir.is_absolute() || line.len() as u64 > cap {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    fs::create_dir_all(dir)?;
    let path = dir.join("pulse.log");
    if let Ok(meta) = path.symlink_metadata() {
        if !meta.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if meta.len() > cap - line.len() as u64 {
            fs::rename(&path, dir.join("pulse.log.1"))?;
        }
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(0o400000)
        .open(path)?
        .write_all(line)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_and_summary() {
        let dir = std::env::temp_dir().join(format!(
            "pulse-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(!dir.exists());
        for i in 0..10 {
            rotate(&dir, &[i; 4], 8).unwrap();
        }
        let a = dir.join("pulse.log");
        let b = dir.join("pulse.log.1");
        assert_eq!(fs::read(&a).unwrap(), [8, 8, 8, 8, 9, 9, 9, 9]);
        assert_eq!(fs::read(&b).unwrap(), [6, 6, 6, 6, 7, 7, 7, 7]);
        assert!(rotate(&dir, b"oversized", 8).is_err());
        fs::remove_file(&a).unwrap();

        let mut session = Session::new(dir.clone());
        session.update(
            Instant::now(),
            Reading::default(),
            &Clock::default(),
            Counts::default(),
            true,
            false,
        );
        let line = fs::read_to_string(&a).unwrap();
        assert!(
            line.contains("event=start")
                && line.contains("reason=no_present")
                && line.contains("calls=0")
        );
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
