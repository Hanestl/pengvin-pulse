//! A single writer per mod session. No per-frame files or remote output.
use crate::metrics::Reading;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
const LIMIT: u64 = 512 * 1024;
pub fn write_sample(
    dir: &Path,
    reading: Reading,
    now: std::time::Instant,
    exit: bool,
) -> io::Result<()> {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let stats = reading.stats;
    let delay_ms = now.elapsed().as_millis();
    let age =
        |v: Option<std::time::Instant>| v.map(|t| now.saturating_duration_since(t).as_millis());
    let rounded = |v: Option<f64>| v.map(|x| (x * 10.).round() / 10.);
    let line = format!(
        "{time} v={} ring={} tick={:.1} window={} coverage={:?} id_rate={:.1} pre={:?} mean={} paused={} background={} accepted={} gaps={} missed={} duplicate={} backwards={} invalid={} unready={} resets={} last={} ring_low={:?} six_n={} six_mean={:?} six_p99={:?} six_max_ms={:.2} rate_age_ms={:?} low_age_ms={:?} event={} delay_ms={} script_rate={:?} host_n={} host_rate={:?} host_mean={:?} host_p99={:?} draw_n={} draw_rate={:?} draw_mean={:?} draw_p99={:?}\n",
        env!("CARGO_PKG_VERSION"),
        reading.count,
        reading.rate,
        reading.window,
        reading.coverage.map(|c| (c * 10.).round() / 10.),
        reading.id_rate,
        reading.pre_rate,
        reading.mean,
        reading.paused,
        reading.background,
        stats.accepted,
        stats.gaps,
        stats.missed,
        stats.duplicates,
        stats.backwards,
        stats.invalid,
        stats.unready,
        stats.resets,
        stats.reason.unwrap_or("none"),
        rounded(reading.low),
        reading.six.n,
        rounded(reading.six.mean),
        rounded(reading.six.boundary),
        reading.six.max_ms,
        age(reading.rate_at),
        age(reading.low_at),
        if exit { "focus_out" } else { "sample" },
        delay_ms,
        rounded(reading.six.rate),
        reading.host.n,
        rounded(reading.host.rate),
        rounded(reading.host.mean),
        rounded(reading.host.boundary),
        reading.draw.n,
        rounded(reading.draw.rate),
        rounded(reading.draw.mean),
        rounded(reading.draw.boundary)
    );
    rotate(dir, line.as_bytes(), LIMIT)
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
        write_sample(
            &dir,
            Reading {
                low: Some(41.6),
                ..Reading::default()
            },
            std::time::Instant::now(),
            true,
        )
        .unwrap();
        let line = fs::read_to_string(&a).unwrap();
        assert!(
            line.contains("ring_low=Some(41.6)")
                && line.contains("six_n=0")
                && line.contains("six_mean=None")
        );
        assert!(line.contains("event=focus_out") && line.contains("draw_n=0"));
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
