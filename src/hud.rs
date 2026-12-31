use crate::{metrics::Reading, sensors::Hardware};
use pengvin_mod::overlay::Overlay;
const MINT: [f32; 4] = [0.40, 0.86, 0.78, 1.];
const WHITE: [f32; 4] = [0.94, 0.97, 1., 1.];
const SOFT: [f32; 4] = [0.66, 0.72, 0.81, 1.];
const GOLD: [f32; 4] = [1., 0.81, 0.5, 1.];
fn int(n: Option<u64>, suffix: &str) -> String {
    n.map_or_else(|| "--".into(), |v| format!("{v}{suffix}"))
}
fn num(n: Option<f64>, suffix: &str) -> String {
    n.map_or_else(|| "--".into(), |v| format!("{v:.1}{suffix}"))
}

pub struct Style {
    pub corner: u32,
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
    pub opacity: f32,
    pub memory_temp: bool,
}
type Color = [f32; 4];
struct Cell(&'static str, String, &'static str, Color);
fn fan(label: &'static str, rpm: Option<u64>) -> Cell {
    Cell(label, int(rpm, ""), "8888", SOFT)
}
fn cells(h: Hardware, mem: bool) -> [Vec<Cell>; 3] {
    let mut gpu = vec![
        Cell("GPU", int(h.gpu, "%"), "100%", MINT),
        Cell("热点", int(h.hot, "°C"), "888°C", SOFT),
    ];
    if mem {
        gpu.push(Cell("显存温度", int(h.memory_temp, "°C"), "888°C", SOFT));
    }
    gpu.extend([
        Cell("", int(h.clock, "MHz"), "8888MHz", WHITE),
        Cell("", int(h.watts, "W"), "888W", WHITE),
        fan("RPM", h.rpm[0]),
    ]);
    let cpu = vec![
        Cell("CPU", int(h.cpu, "%"), "100%", MINT),
        Cell("", int(h.package, "°C"), "888°C", WHITE),
        fan("RPM", h.rpm[1]),
        Cell("显存", num(h.vram, "G"), "88.8G", MINT),
        Cell("内存", num(h.ram, "G"), "88.8G", MINT),
    ];
    let fans = vec![
        fan("前部 RPM", h.rpm[4]),
        fan("底部 RPM", h.rpm[3]),
        fan("后顶 RPM", h.rpm[2]),
    ];
    [gpu, cpu, fans]
}
fn low_text(r: Reading) -> String {
    if r.paused {
        return "暂停".into();
    }
    if r.coverage == Some(0.) {
        return "缺样".into();
    }
    match r.low {
        None => "采样中".into(),
        Some(v) if r.reliable() => format!("{v:.1}"),
        Some(v) => format!("~{v:.1}"),
    }
}
fn origin(screen: f32, extent: f32, pad: f32, offset: f32, far: bool) -> f32 {
    let space = (screen - extent).max(0.);
    let inset = pad.min(space / 2.);
    let pos = (offset + inset).min(space - inset);
    if far { space - pos } else { pos }
}

// Keep the number and its unit in separate font runs. Large numerals may
// select the host display font, which has no Chinese glyphs.
struct Area<'a> {
    surface: &'a Overlay,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}
impl Area<'_> {
    fn text(&self, value: &str, scale: f32, color: Color, align: u8) {
        if value.is_empty() || self.width <= 0. {
            return;
        }
        let s = self.surface;
        let (w, h) = s.measure(value, scale);
        let fit = scale
            * (self.width / w.max(1.))
                .min(self.height / h.max(1.))
                .min(1.);
        let (_, height) = s.measure(value, fit);
        s.text(
            self.x + self.width * f32::from(align) * 0.5,
            self.y + (self.height - height) * 0.5,
            value,
            fit,
            color,
            i32::from(align),
        );
    }
}
pub fn draw(s: &Overlay, r: Reading, h: Hardware, style: Style, debug: Option<&str>) {
    if s.width < 320. || s.height < 160. {
        return;
    }
    let rows = cells(h, style.memory_temp);
    // At 2160p the old default was 1.35. Use actual line metrics to size the card.
    let mut size = (s.height / 2160.).clamp(0.72, 1.1) * style.scale;
    let mut widths = [[0.; 6]; 3];
    let mut labels = [[0.; 6]; 3];
    let mut totals = [0.; 3];
    let mut body = 0.0f32;
    let mut head = 0.;
    let mut pad = 0.;
    let mut step = 0.;
    for _ in 0..4 {
        let (u, line) = s.measure("0", size);
        if u <= 0. || line <= 0. {
            return;
        }
        pad = u * 0.85;
        step = (line * 1.18).ceil();
        head = s.measure("1% Low", size * 0.86).0 + s.measure("~888.8", size).0 + u;
        body = 0.;
        for (i, row) in rows.iter().enumerate() {
            totals[i] = 0.;
            for (j, cell) in row.iter().enumerate() {
                let lw = if cell.0.is_empty() {
                    0.
                } else {
                    s.measure(cell.0, size).0 + 0.55 * u
                };
                labels[i][j] = lw;
                widths[i][j] = lw + s.measure(cell.2, size).0;
                totals[i] += widths[i][j];
            }
            body = body.max(totals[i] + (row.len() - 1) as f32 * u * 1.25);
        }
        let ratio = (s.width - 24.) / (head + body + 4. * pad);
        if ratio >= 1. {
            break;
        }
        size *= ratio * 0.97;
    }
    let width = head + body + 4. * pad;
    let top = step * 0.18;
    let height = top * 2. + step * if debug.is_some() { 4. } else { 3. };
    let margin = (s.height / 180.).clamp(5., 16.);
    let x = origin(s.width, width, margin, style.dx, style.corner % 2 == 1);
    let y = origin(s.height, height, margin, style.dy, style.corner >= 2);
    s.rect(
        x,
        y,
        width,
        height,
        [0.045, 0.071, 0.108, style.opacity],
        pad * 0.6,
    );
    let split = x + head + 2. * pad;
    let base = y + top;
    s.rect(
        split,
        base + step * 0.12,
        (s.height / 1440.).max(1.),
        step * 2.76,
        [0.55, 0.68, 0.8, 0.32],
        0.,
    );
    let area = |left, top, width, height| Area {
        surface: s,
        x: left,
        y: top,
        width,
        height,
    };
    let left = x + pad;
    let unit_w = head * 0.37;
    let number_w = head - unit_w - pad * 0.35;
    if r.paused || r.rate <= 0. {
        let state = if r.background {
            "后台暂停"
        } else if r.paused {
            "暂停"
        } else {
            "采样中"
        };
        area(left, base, head, 2. * step).text(state, size * 1.25, SOFT, 1);
    } else {
        area(left, base, number_w, step * 2.).text(
            &format!("{:.0}", r.rate),
            size * 2.08,
            WHITE,
            1,
        );
        area(left + head - unit_w, base, unit_w, step * 2.).text("回调/秒", size * 0.84, MINT, 1);
    }
    let low_y = base + 2. * step;
    let low_w = s.measure("1% Low", size * 0.86).0;
    area(left, low_y, low_w, step).text("1% Low", size * 0.86, SOFT, 0);
    area(
        left + low_w + pad * 0.35,
        low_y,
        head - low_w - pad * 0.35,
        step,
    )
    .text(&low_text(r), size, GOLD, 2);
    for (i, row) in rows.iter().enumerate() {
        let gap = (body - totals[i]) / (row.len() - 1) as f32;
        let mut cursor = split + pad;
        let top = base + step * i as f32;
        for (j, Cell(label, value, _, color)) in row.iter().enumerate() {
            let lw = labels[i][j];
            let w = widths[i][j];
            area(cursor, top, lw, step).text(label, size, *color, 0);
            area(cursor + lw, top, w - lw, step).text(value, size, WHITE, 2);
            cursor += w + gap;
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

        area(left, base + step * 3., width - 2. * pad, step).text(&info, size * 0.88, SOFT, 0);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouped_fans() {
        let h = Hardware {
            rpm: [Some(1), Some(2), Some(3), Some(4), Some(5)],
            ..Hardware::default()
        };
        for mem in [true, false] {
            let rows = cells(h, mem);
            assert_eq!(rows[0].len(), 5 + usize::from(mem));
            assert_eq!(rows[0].last().unwrap().1, "1");
            assert_eq!(rows[1][2].1, "2");
            assert_eq!(
                rows[2].iter().map(|c| c.1.as_str()).collect::<Vec<_>>(),
                ["5", "4", "3"]
            );
        }
    }
    #[test]
    fn quality_states() {
        let mut r = Reading::default();
        assert_eq!(low_text(r), "采样中");
        r.low = Some(41.2);
        r.coverage = Some(89.);
        assert_eq!(low_text(r), "~41.2");
        r.coverage = Some(90.);
        assert_eq!(low_text(r), "41.2");
        r.coverage = Some(0.);
        assert_eq!(low_text(r), "缺样");
        r.paused = true;
        assert_eq!(low_text(r), "暂停");
    }
    #[test]
    fn inset_is_bounded() {
        assert_eq!(origin(1920., 700., 12., 90., true), 1118.);
        assert_eq!(origin(1080., 100., 12., 2160., false), 968.);
        assert_eq!(origin(1080., 100., 12., 2160., true), 12.);
    }
}
