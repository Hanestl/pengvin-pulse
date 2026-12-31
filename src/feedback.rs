//! Linux x86-64: optional reader for the host’s performance history.
//! Read only our own process’s named performance memfd. Never consume Vulkan feedback.
use crate::metrics::{Comparison, Recent};
use std::{
    fs::{self, File},
    io,
    os::unix::fs::FileExt,
    time::{Duration, Instant},
};
const NAME: &str = "/memfd:pengvin-performance (deleted)";
const MAGIC: u64 = 0x3146_5245_5056_5850;
const SLOTS: u64 = 32768;
const HEADER: u64 = 4096;
const SIZE: u64 = HEADER + 16 * SLOTS;
const MAX_BATCH: u64 = 2048;
const HALF: u64 = 500_000_000;
const LOAD: u8 = 32;

// The producer timestamps records with CLOCK_MONOTONIC, not Unix time.
fn monotonic_ns() -> Option<u64> {
    unsafe extern "C" {
        fn clock_gettime(clock: i32, out: *mut [i64; 2]) -> i32;
    }
    let mut ts = [0; 2];
    // SAFETY: Linux x86-64 timespec consists of two signed 64-bit words.
    if unsafe { clock_gettime(1, &mut ts) } != 0 {
        return None;
    }
    Some(ts[0] as u64 * 1_000_000_000 + ts[1] as u64)
}
fn word(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[..8].try_into().unwrap())
}
fn head(file: &File) -> io::Result<u64> {
    let mut h = [0; 16];
    file.read_exact_at(&mut h, 0)?;
    if word(&h) != MAGIC || file.metadata()?.len() != SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(word(&h[8..]))
}
fn discover() -> Result<File, &'static str> {
    use std::os::unix::fs::MetadataExt;
    // Snapshot candidate paths before opening anything: our own read-only fd
    // is also visible under /proc/self/fd and must not become a second source.
    let candidates: Vec<_> = fs::read_dir("/proc/self/fd")
        .map_err(|_| "unavailable")?
        .flatten()
        .map(|e| e.path())
        .filter(|p| fs::read_link(p).is_ok_and(|n| n.as_os_str() == NAME))
        .collect();
    let mut found = None;
    for p in candidates {
        let before = fs::metadata(&p).map_err(|_| "unavailable")?;
        if !before.is_file() || before.len() != SIZE {
            return Err("layout");
        }
        let file = File::open(&p).map_err(|_| "denied")?;
        let meta = file.metadata().map_err(|_| "layout")?;
        let key = (meta.dev(), meta.ino());
        if key != (before.dev(), before.ino())
            || !fs::read_link(&p).is_ok_and(|n| n.as_os_str() == NAME)
            || head(&file).is_err()
        {
            return Err("layout");
        }
        if found.as_ref().is_some_and(|(id, _)| *id != key) {
            return Err("ambiguous");
        }
        found = Some((key, file));
    }
    found.map(|(_, f)| f).ok_or("absent")
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Feedback {
    pub status: &'static str,
    pub flags: u8,
    pub frames: u32,
    pub generated: u32,
    pub confirmed: u32,
    pub span_ns: u64,
    pub at: Option<Instant>,
    pub timing: Comparison,
    pub resets: u64,
}
impl Feedback {
    pub fn fps(self, now: Instant) -> Option<u32> {
        if self.status != "ok"
            || self.span_ns < HALF
            || self.generated == 0
            || self.confirmed == 0
            || self
                .at
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(500))
        {
            return None;
        }
        let rate = (self.confirmed as f64 * 1e9 / self.span_ns as f64).round();
        (1.0..=2000.0).contains(&rate).then_some(rate as u32)
    }
}
#[derive(Clone, Copy, Debug)]
struct Record {
    ns: u64,
    flags: u8,
    generated: u8,
    confirmed: u8,
    settings: u8,
}
impl Record {
    fn parse(slot: &[u8]) -> Self {
        let w = word(&slot[8..]);
        Self {
            ns: word(slot),
            flags: (w >> 48) as u8,
            generated: ((w >> 32) & 15) as u8,
            confirmed: ((w >> 36) & 15) as u8,
            settings: (w >> 56) as u8,
        }
    }
}
#[derive(Default)]
struct History {
    samples: std::collections::VecDeque<Record>,
    recent: Recent,
    refreshed: Option<Instant>,
    cached: Comparison,
    scratch: Vec<Duration>,
    resets: u64,
}
impl History {
    fn clear(&mut self) {
        if !self.samples.is_empty() {
            self.resets += 1;
        }
        self.samples.clear();
        self.recent = Recent::default();
        self.refreshed = None;
        self.cached = Comparison::default();
    }
    fn add(&mut self, r: Record, at: Instant) -> Result<(), &'static str> {
        // Menu, keyboard focus and input discovery do not determine whether
        // frames were displayed. Only stop at an explicit load boundary.
        if r.flags & LOAD != 0 {
            self.clear();
            return Err("loading");
        }
        if r.generated == 15 || r.confirmed == 15 {
            self.clear();
            return Err("saturated");
        }
        if let Some(prev) = self.samples.back().copied() {
            let dt = r.ns.saturating_sub(prev.ns);
            if dt == 0 || dt >= 1_500_000_000 || r.settings != prev.settings {
                self.clear();
            } else {
                self.recent.add(at, Duration::from_nanos(dt));
            }
        }
        self.samples.push_back(r);
        // Keep the boundary just before the last half second, as F3 does.
        while self.samples.len() > 3 && r.ns - self.samples[1].ns >= HALF {
            self.samples.pop_front();
        }
        if self.samples.len() > 4096 {
            self.clear();
            return Err("overflow");
        }
        Ok(())
    }
    fn summary(&mut self, now: Instant) -> Feedback {
        let mut out = Feedback {
            status: "warming",
            resets: self.resets,
            ..Feedback::default()
        };
        let Some(last) = self.samples.back() else {
            return out;
        };
        out.flags = last.flags;
        out.span_ns = last.ns - self.samples[0].ns;
        out.frames = (self.samples.len() - 1) as u32;
        if self
            .refreshed
            .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(500))
        {
            self.cached = self.recent.snapshot(now, &mut self.scratch);
            self.refreshed = Some(now);
        }
        out.timing = self.cached;
        for r in self.samples.iter().skip(1) {
            out.generated += u32::from(r.generated);
            out.confirmed += u32::from(r.confirmed);
        }
        if out.span_ns >= HALF && out.frames >= 2 {
            let recent = |generated: bool| {
                self.samples
                    .iter()
                    .rev()
                    .take(out.frames as usize)
                    .take_while(|r| last.ns - r.ns < 180_000_000)
                    .any(|r| {
                        if generated {
                            r.generated > 0
                        } else {
                            r.confirmed > 0
                        }
                    })
            };
            out.status = if !recent(true) {
                "no_generation"
            } else if !recent(false) {
                "no_confirmation"
            } else if out.confirmed > 2 * (out.frames + out.generated) + 4 {
                "implausible"
            } else {
                "ok"
            };
        }
        out
    }
}

pub struct Reader {
    file: Result<File, &'static str>,
    next: Option<u64>,
    history: History,
    buf: Vec<u8>,
    latest: Feedback,
    epoch: u64,
}
impl Reader {
    pub fn open() -> Self {
        Self {
            file: discover(),
            next: None,
            history: History::default(),
            buf: Vec::new(),
            latest: Feedback::default(),
            epoch: 0,
        }
    }
    pub fn poll(&mut self, now: Instant, epoch: u64) -> Feedback {
        if epoch != self.epoch {
            self.history.clear();
            self.next = None;
            self.epoch = epoch;
            self.latest = Feedback {
                status: "warming",
                ..Feedback::default()
            };
        }
        match self.read(now) {
            Ok(snapshot) => {
                self.latest = snapshot;
                snapshot
            }
            Err(status) => {
                self.history.clear();
                self.latest = Feedback {
                    status,
                    resets: self.history.resets,
                    ..Feedback::default()
                };
                self.latest
            }
        }
    }
    fn read(&mut self, now: Instant) -> Result<Feedback, &'static str> {
        let f = self.file.as_ref().map_err(|s| *s)?;
        let end = head(f).map_err(|_| "layout")?;
        let Some(start) = self.next.replace(end) else {
            return Err("warming");
        };
        if end < start || end - start > MAX_BATCH {
            return Err("overrun");
        }
        if end == start {
            let out = self.latest;
            if out
                .at
                .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_millis(500))
            {
                return Err("stale");
            }
            return Ok(out);
        }
        read_slots(f, start, end, &mut self.buf).map_err(|_| "read_error")?;
        let after = head(f).map_err(|_| "layout")?;
        if after < end || after - start >= SLOTS {
            return Err("overrun");
        }
        let clock = monotonic_ns().ok_or("clock")?;
        let mut state = Ok(());
        let mut last = 0;
        let mut flags = 0;
        for raw in self.buf.as_chunks::<16>().0 {
            let r = Record::parse(raw);
            flags = r.flags;
            if r.ns > clock || clock - r.ns > 2_000_000_000 || r.ns <= last {
                return Err("timestamp");
            }
            last = r.ns;
            let at = now
                .checked_sub(Duration::from_nanos(clock - r.ns))
                .ok_or("timestamp")?;
            state = self.history.add(r, at);
        }
        let age = clock - last;
        if age >= HALF {
            return Err("stale");
        }
        let mut out = self.history.summary(now);
        if let Err(status) = state {
            out.status = status;
        }
        out.flags = flags;
        out.at = now.checked_sub(Duration::from_nanos(age));
        Ok(out)
    }
}
fn read_slots(f: &File, start: u64, end: u64, buf: &mut Vec<u8>) -> io::Result<()> {
    let index = start % SLOTS;
    let len = end - start;
    let first = len.min(SLOTS - index);
    buf.resize(len as usize * 16, 0);
    let (a, b) = buf.split_at_mut(first as usize * 16);
    f.read_exact_at(a, HEADER + index * 16)?;
    if !b.is_empty() {
        f.read_exact_at(b, HEADER)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(i: u64, g: u8, c: u8) -> Record {
        Record {
            ns: i * 20_000_000,
            generated: g,
            confirmed: c,
            flags: 19,
            settings: 1,
        }
    }
    #[test]
    fn counted_not_doubled() {
        let t = Instant::now();
        let mut h = History::default();
        for i in 0..=300 {
            h.add(
                frame(i, 1, if i == 299 { 1 } else { 2 }),
                t + Duration::from_millis(i * 20),
            )
            .unwrap();
        }
        let now = t + Duration::from_secs(6);
        let mut v = h.summary(now);
        v.at = Some(now);
        assert_eq!((v.frames, v.generated, v.confirmed), (25, 25, 49));
        assert_eq!(v.fps(now), Some(98));
        assert_eq!(v.timing.mean, Some(50.));
        assert_eq!(v.fps(now + Duration::from_millis(500)), None);
    }
    #[test]
    fn focus_bit_alone_is_not_a_pause() {
        let mut h = History::default();
        let t = Instant::now();
        for i in 0..80 {
            let at = t + Duration::from_millis(i * 20);
            let flags = match i {
                30..=39 => 27,
                40..=49 => 29,
                50..=59 => 24,
                60..=69 => 21,
                _ => 19,
            };
            h.add(
                Record {
                    flags,
                    ..frame(i, 1, 2)
                },
                at,
            )
            .unwrap();
            if i >= 25 {
                let mut v = h.summary(at);
                v.at = Some(at);
                assert_eq!(v.fps(at), Some(100));
                assert_eq!(v.resets, 0);
            }
        }
        for i in 80..100 {
            h.add(
                Record {
                    flags: 27,
                    ..frame(i, 1, 0)
                },
                t + Duration::from_millis(i * 20),
            )
            .unwrap();
        }
        assert_eq!(
            h.summary(t + Duration::from_secs(2)).status,
            "no_confirmation"
        );
    }
    #[test]
    fn no_fabrication() {
        for (g, c, why) in [
            (0, 1, "no_generation"),
            (1, 0, "no_confirmation"),
            (1, 12, "implausible"),
        ] {
            let mut h = History::default();
            let t = Instant::now();
            for i in 0..30 {
                h.add(frame(i, g, c), t).unwrap();
            }
            assert_eq!(h.summary(t).status, why);
            assert_eq!(h.summary(t).fps(t), None);
        }
    }
    #[test]
    fn boundaries() {
        let mut h = History::default();
        let t = Instant::now();
        for i in 0..30 {
            h.add(frame(i, 1, 2), t).unwrap();
        }
        h.add(frame(29, 1, 1), t).unwrap();
        assert_eq!(h.summary(t).status, "warming");
        for (flags, why) in [(33, "loading"), (41, "loading")] {
            assert_eq!(
                h.add(
                    Record {
                        flags,
                        ..frame(30, 1, 2)
                    },
                    t
                ),
                Err(why)
            );
        }
        assert_eq!(h.add(frame(31, 1, 15), t), Err("saturated"));
    }
    #[test]
    fn real_memfd_wrap_and_layout() {
        use std::os::fd::FromRawFd;
        unsafe extern "C" {
            fn memfd_create(name: *const std::ffi::c_char, flags: u32) -> i32;
        }
        // SAFETY: the name is a static C string and the fresh descriptor has one owner.
        let fd = unsafe { memfd_create(c"pengvin-performance".as_ptr(), 1) };
        assert!(fd >= 0);
        let f = unsafe { File::from_raw_fd(fd) };
        f.set_len(SIZE).unwrap();
        assert!(head(&f).is_err());
        f.write_all_at(&MAGIC.to_le_bytes(), 0).unwrap();
        let start = SLOTS - 13;
        f.write_all_at(&start.to_le_bytes(), 8).unwrap();
        let duplicate = f.try_clone().unwrap();
        let mut reader = Reader::open();
        drop(duplicate);
        assert_eq!(reader.poll(Instant::now(), 1).status, "warming");
        let now = monotonic_ns().unwrap();
        for i in 0..=25 {
            let at = HEADER + ((start + i) % SLOTS) * 16;
            f.write_all_at(&(now - (25 - i) * 20_000_000).to_le_bytes(), at)
                .unwrap();
            let w = (19u64 << 48) | (1 << 32) | ((if i == 25 { 1 } else { 2 }) << 36);
            f.write_all_at(&w.to_le_bytes(), at + 8).unwrap();
        }
        f.write_all_at(&(start + 26).to_le_bytes(), 8).unwrap();
        let t = Instant::now();
        let v = reader.poll(t, 1);
        assert_eq!(v.fps(t), Some(98));
        assert_eq!(reader.poll(t + Duration::from_secs(1), 1).status, "stale");
        f.write_all_at(&(start + 5000).to_le_bytes(), 8).unwrap();
        assert_eq!(reader.poll(t, 1).status, "overrun");
        let second = unsafe { memfd_create(c"pengvin-performance".as_ptr(), 1) };
        assert!(second >= 0);
        let another = unsafe { File::from_raw_fd(second) };
        another.set_len(SIZE).unwrap();
        another.write_all_at(&MAGIC.to_le_bytes(), 0).unwrap();
        assert_eq!(discover().unwrap_err(), "ambiguous");
        drop(another);
        f.set_len(128).unwrap();
        assert_eq!(reader.poll(t, 1).status, "layout");
    }
}
