use crate::{metrics::Reading, sensors::Hardware};
use pengvin_mod::overlay::Overlay;
const MINT: [f32; 4] = [0.42, 0.93, 0.84, 1.];
const WHITE: [f32; 4] = [0.94, 0.97, 1., 1.];
const SOFT: [f32; 4] = [0.70, 0.78, 0.89, 1.];
const GOLD: [f32; 4] = [1., 0.81, 0.5, 1.];
fn int(n: Option<u64>, suffix: &str) -> String {
    n.map_or_else(|| "--".into(), |v| format!("{v}{suffix}"))
}
fn num(n: Option<f64>, suffix: &str) -> String {
    n.map_or_else(|| "--".into(), |v| format!("{v:.1}{suffix}"))
}

pub struct Style {
    pub corner: u32,
    pub scale: f32,
    pub opacity: f32,
    pub memory_temp: bool,
}
type Color = [f32; 4];
struct Cell(&'static str, String, Color);
fn cells(r: Reading, h: Hardware, memory_temp: bool) -> [Vec<Cell>; 3] {
    let mut top = vec![
        Cell("GPU", int(h.gpu, "%"), MINT),
        Cell("", int(h.edge, "°C"), WHITE),
        Cell("热点", int(h.hot, "°C"), SOFT),
    ];
    if memory_temp {
        top.push(Cell("显存温度", int(h.memory_temp, "°C"), SOFT));
    }
    top.extend([
        Cell("", int(h.clock, "MHz"), WHITE),
        Cell("", int(h.watts, "W"), WHITE),
        Cell("CPU", int(h.cpu, "%"), MINT),
        Cell("", int(h.package, "°C"), WHITE),
    ]);
    let fans = [
        ("RPM  GPU", 0),
        ("CPU", 1),
        ("前部", 4),
        ("底部", 3),
        ("后顶", 2),
    ]
    .into_iter()
    .map(|(label, i)| Cell(label, int(h.rpm[i], ""), SOFT))
    .collect();
    let quality = if r.reliable() { SOFT } else { GOLD };
    let lower = vec![
        Cell(
            if r.paused { "暂停" } else { "回调/秒" },
            num((r.rate > 0.).then_some(r.rate), ""),
            GOLD,
        ),
        Cell("1% Low", num(r.low.filter(|_| r.reliable()), ""), quality),
        Cell("显存", num(h.vram, "GiB"), MINT),
        Cell("内存", num(h.ram, "GiB"), MINT),
    ];
    [top, fans, lower]
}

// Reserve widths using worst-case strings. Give all spare width to gaps,
// never to the distance between a label and its value.
fn templates(mem: bool) -> [Vec<&'static str>; 3] {
    let mut top = vec!["100%", "888°C", "888°C"];
    if mem {
        top.push("888°C");
    }
    top.extend(["8888MHz", "888W", "100%", "888°C"]);
    [
        top,
        vec!["8888"; 5],
        vec!["888.8", "888.8", "88.8GiB", "88.8GiB"],
    ]
}
pub fn draw(s: &Overlay, r: Reading, h: Hardware, style: Style, debug: Option<&str>) {
    if s.width < 120. || s.height < 80. {
        return;
    }
    let rows = cells(r, h, style.memory_temp);
    let examples = templates(style.memory_temp);
    let mut size = (s.height / 1600.).clamp(0.52, 1.65) * style.scale;
    let mut widths = [[0.0f32; 8]; 3];
    let mut totals = [0.0f32; 3];
    let mut content = 0.0f32;
    for _ in 0..2 {
        let unit = s.measure("0", size).0;
        if unit <= 0. {
            return;
        }
        content = 0.;
        for (i, row) in rows.iter().enumerate() {
            totals[i] = 0.;
            for (j, cell) in row.iter().enumerate() {
                let label = if cell.0.is_empty() {
                    0.
                } else {
                    s.measure(cell.0, size).0 + unit * 0.6
                };
                widths[i][j] = label + s.measure(examples[i][j], size).0;
                totals[i] += widths[i][j];
            }
            content = content.max(totals[i] + (row.len() - 1) as f32 * unit * 1.25);
        }
        if content + unit * 2. <= s.width - 32. {
            break;
        }
        size *= (s.width - 36.) / (content + unit * 2.);
    }
    let (unit, line) = s.measure("0", size);
    if unit <= 0. || line <= 0. {
        return;
    }
    let step = line * 1.30;
    let height = step * if debug.is_some() { 4.32 } else { 3.32 };
    let width = content + 2. * unit;
    let pad = (10. * size).min(15.);
    let x = if style.corner % 2 == 1 {
        s.width - pad - width
    } else {
        pad
    };
    let y = if style.corner >= 2 {
        s.height - pad - height
    } else {
        pad
    };
    s.rect(
        x,
        y,
        width,
        height,
        [0.035, 0.064, 0.105, style.opacity],
        7. * size,
    );
    for (i, row) in rows.iter().enumerate() {
        let gap = (content - totals[i]) / (row.len() - 1) as f32;
        let mut left = x + unit;
        let baseline = y + line * 0.32 + step * i as f32;
        for (j, Cell(label, value, color)) in row.iter().enumerate() {
            let mut start = left;
            let right = left + widths[i][j];
            if !label.is_empty() {
                s.text(left, baseline, label, size, *color, 0);
                start += s.measure(label, size).0 + 0.6 * unit;
            }
            let fitted = size * ((right - start) / s.measure(value, size).0.max(1.)).min(1.);
            s.text(right, baseline, value, fitted, WHITE, 2);
            left = right + gap;
        }
    }
    if let Some(log) = debug {
        let st = r.stats;
        let info = format!(
            "{}/{}  {}  覆盖 {}  编号/秒 {:.1}  超分前 {}  跳号 {}  未就绪 {}  重置 {}·{}  日志{}",
            r.count,
            r.window,
            if r.mean { "平均" } else { "分位" },
            num(r.coverage, "%"),
            r.id_rate,
            num(r.pre_rate, ""),
            st.gaps,
            st.unready,
            st.resets,
            match st.reason {
                Some("manual") => "手动",
                Some("idle10s") => "中断",
                Some("window") => "改窗口",
                _ => "无",
            },
            log
        );
        let scale = size.min(size * content / s.measure(&info, size).0.max(1.));
        s.text(x + unit, y + line * 0.32 + step * 3., &info, scale, SOFT, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_samples_and_layout() {
        for mem in [true, false] {
            let r = Reading {
                low: Some(43.),
                coverage: Some(0.),
                ..Reading::default()
            };
            let rows = cells(r, Hardware::default(), mem);
            for (row, widths) in rows.iter().zip(templates(mem)) {
                assert_eq!(row.len(), widths.len());
                assert!(row.len() <= 8);
            }
            assert_eq!(rows[2][1].1, "--");
            assert_eq!(rows[1].len(), 5);
            assert_eq!(
                rows[2].iter().map(|c| c.0).collect::<Vec<_>>(),
                ["回调/秒", "1% Low", "显存", "内存"]
            );
        }
    }
}
