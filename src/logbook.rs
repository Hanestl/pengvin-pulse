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
pub fn append(dir: &Path, reading: Reading, enabled: bool) -> io::Result<()> {
    if !enabled {
        return Ok(());
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let stats = reading.stats;
    let line = format!(
        "{time} v={} ring={} tick={:.1} window={} coverage={:?} id_rate={:.1} pre={:?} mean={} paused={} background={} accepted={} gaps={} missed={} duplicate={} backwards={} invalid={} unready={} resets={} last={}\n",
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
        stats.reason.unwrap_or("none")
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
    fn rotation_and_disable() {
        let dir = std::env::temp_dir().join(format!(
            "pulse-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        append(&dir, Reading::default(), false).unwrap();
        assert!(!dir.exists());
        for i in 0..10 {
            rotate(&dir, &[i; 4], 8).unwrap();
        }
        let a = dir.join("pulse.log");
        let b = dir.join("pulse.log.1");
        assert_eq!(fs::read(&a).unwrap(), [8, 8, 8, 8, 9, 9, 9, 9]);
        assert_eq!(fs::read(&b).unwrap(), [6, 6, 6, 6, 7, 7, 7, 7]);
        assert!(rotate(&dir, b"oversized", 8).is_err());
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
