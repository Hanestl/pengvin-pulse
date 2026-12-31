//! Read-only Linux counters. Resolve controller names, never fixed hwmon indices.
use std::{
    fs,
    path::{Path, PathBuf},
};
#[derive(Default, Debug, Clone, Copy)]
pub struct Hardware {
    pub gpu: Option<u64>,
    pub cpu: Option<u64>,
    pub edge: Option<u64>,
    pub hot: Option<u64>,
    pub memory_temp: Option<u64>,
    pub package: Option<u64>,
    pub clock: Option<u64>,
    pub watts: Option<u64>,
    pub ram: Option<f64>,
    pub vram: Option<f64>,
    pub rpm: [Option<u64>; 5],
}
fn number(dir: &Path, key: &str) -> Option<u64> {
    fs::read_to_string(dir.join(key)).ok()?.trim().parse().ok()
}
fn usage(text: &str) -> Option<(u64, u64)> {
    let mut fields = text.lines().next()?.split_ascii_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let v = fields
        .take(8)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some((v.iter().sum(), v.get(3)? + v.get(4)?))
}
fn memory(text: &str) -> Option<f64> {
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))?
            .split_ascii_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
    };
    Some(field("MemTotal:")?.checked_sub(field("MemAvailable:")?)? as f64 / 1048576.)
}
#[derive(Default)]
pub struct Sensors {
    gpu: Option<PathBuf>,
    cpu: Option<PathBuf>,
    board: Option<PathBuf>,
    prev: Option<(u64, u64)>,
}
impl Sensors {
    pub fn discover() -> Self {
        let mut s = Self::default();
        for entry in fs::read_dir("/sys/class/hwmon")
            .into_iter()
            .flatten()
            .flatten()
        {
            let p = entry.path();
            match fs::read_to_string(p.join("name"))
                .unwrap_or_default()
                .trim()
            {
                "amdgpu"
                    if s.gpu.as_ref().is_none_or(|old| {
                        number(&p, "device/mem_info_vram_total")
                            > number(old, "device/mem_info_vram_total")
                    }) =>
                {
                    s.gpu = Some(p)
                }
                "coretemp"
                    if fs::read_to_string(p.join("temp1_label"))
                        .is_ok_and(|v| v.contains("Package")) =>
                {
                    s.cpu = Some(p)
                }
                name if name.starts_with("it8689") => s.board = Some(p),
                _ => {}
            }
        }
        s
    }
    pub fn sample(&mut self) -> Hardware {
        let mut h = Hardware::default();
        if let Some(p) = &self.gpu {
            h.gpu = number(p, "device/gpu_busy_percent");
            h.edge = number(p, "temp1_input").map(|v| v / 1000);
            h.hot = number(p, "temp2_input").map(|v| v / 1000);
            if fs::read_to_string(p.join("temp3_label"))
                .is_ok_and(|v| v.trim().eq_ignore_ascii_case("mem"))
            {
                h.memory_temp = number(p, "temp3_input").map(|v| v / 1000);
            }
            h.watts = number(p, "power1_average")
                .or_else(|| number(p, "power1_input"))
                .map(|v| v / 1_000_000);
            h.clock = number(p, "freq1_input").map(|v| v / 1_000_000);
            h.vram = number(p, "device/mem_info_vram_used").map(|v| v as f64 / 1073741824.);
            h.rpm[0] = number(p, "fan1_input");
        }
        if let Some(p) = &self.board {
            for (i, slot) in h.rpm.iter_mut().enumerate().skip(1) {
                *slot = number(p, &format!("fan{i}_input"));
            }
        }
        h.package = self
            .cpu
            .as_ref()
            .and_then(|p| number(p, "temp1_input"))
            .map(|v| v / 1000);
        h.ram = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| memory(&s));
        if let Some((total, idle)) = fs::read_to_string("/proc/stat")
            .ok()
            .and_then(|s| usage(&s))
            && let Some((t, i)) = self.prev.replace((total, idle))
            && total > t
            && idle >= i
        {
            h.cpu =
                Some(((total - t).saturating_sub(idle - i) * 100 + (total - t) / 2) / (total - t));
        }
        h
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counters() {
        assert_eq!(usage("cpu  1 2 3 4 5 6 7 8 9 10"), Some((36, 9)));
        assert_eq!(usage("cpu 3"), None);
        assert_eq!(
            memory(
                "MemTotal: 2097152 kB
MemAvailable: 1048576 kB"
            ),
            Some(1.)
        );
        assert_eq!(memory(""), None);
    }
    #[test]
    #[ignore = "only for the development rig"]
    fn rig() {
        let mut s = Sensors::discover();
        s.sample();
        std::thread::sleep(std::time::Duration::from_millis(510));
        let h = s.sample();
        println!("{h:?}");
        assert!(h.rpm.iter().all(Option::is_some));
        assert!(
            h.gpu.is_some()
                && h.cpu.is_some()
                && h.hot.is_some()
                && h.package.is_some()
                && h.watts.is_some()
                && h.ram.is_some()
                && h.vram.is_some()
                && h.clock.is_some()
        );
    }
}
