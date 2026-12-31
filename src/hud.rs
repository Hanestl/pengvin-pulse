use crate::{
    labels::{self, Label, Labels},
    metrics::{Reading, fresh},
    present::{self, Choice, Report},
    sensors::Hardware,
};
use pengvin_mod::overlay::Overlay;
use std::time::Instant;
const MINT: [f32; 4] = [0.40, 0.86, 0.78, 1.];
const WHITE: [f32; 4] = [0.94, 0.97, 1., 1.];
const SOFT: [f32; 4] = [0.76, 0.81, 0.88, 1.];
const GOLD: [f32; 4] = [1., 0.81, 0.5, 1.];
fn int(n: Option<u64>, suffix: &str) -> String {
    n.map_or_else(|| "—".into(), |v| format!("{v}{suffix}"))
}
fn num(n: Option<f64>, suffix: &str) -> String {
    n.map_or_else(|| "—".into(), |v| format!("{v:.1}{suffix}"))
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
        fan("RPM  前部", h.rpm[4]),
        fan("底部", h.rpm[3]),
        fan("后顶", h.rpm[2]),
    ];
    [gpu, cpu, fans]
}
pub(crate) fn numbers(r: Reading, now: std::time::Instant) -> (String, String) {
    let main = if fresh(now, r.rate_at) && r.rate.is_finite() && r.rate > 0. {
        if r.rate < 1. {
            format!("{:.1}", r.rate)
        } else {
            format!("{:.0}", r.rate)
        }
    } else {
        "—".into()
    };
    let low = num(
        r.low
            .filter(|v| v.is_finite() && *v > 0. && fresh(now, r.low_at)),
        "",
    );
    (main, low)
}
fn origin(screen: f32, extent: f32, pad: f32, offset: f32, far: bool) -> f32 {
    let space = (screen - extent).max(0.);
    let inset = pad.min(space / 2.);
    let pos = (offset + inset).min(space - inset);
    if far { space - pos } else { pos }
}

// Fit each text run independently so the card keeps its original footprint.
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
        if value == "—" {
            let w = (self.height * 0.60).min(self.width).round().max(1.);
            let thick = (self.height * 0.065).round().max(1.);
            let x = self.x + (self.width - w) * f32::from(align) * 0.5;
            s.rect(
                x.round(),
                (self.y + (self.height - thick) * 0.5).round(),
                w,
                thick,
                color,
                0.,
            );
            return;
        }
        let (w, h) = s.measure(value, scale);
        let fit = scale
            * (self.width / w.max(1.))
                .min(self.height / h.max(1.))
                .min(1.);
        let height = if fit == scale {
            h
        } else {
            s.measure(value, fit).1
        };
        s.text(
            (self.x + self.width * f32::from(align) * 0.5).round(),
            (self.y + (self.height - height) * 0.5).round(),
            value,
            fit,
            color,
            i32::from(align),
        );
    }
}
// Geometry depends only on the viewport, style and native glyph metrics.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    screen: [f32; 2],
    scale: f32,
    mem: bool,
    unit: (f32, f32),
}
struct Layout {
    key: Key,
    size: f32,
    widths: [[f32; 6]; 3],
    labels: [[f32; 6]; 3],
    totals: [f32; 3],
    body: f32,
    head: f32,
    pad: f32,
    step: f32,
    width: f32,
    top: f32,
    height: f32,
}
impl Layout {
    fn build(
        key: Key,
        rows: &[Vec<Cell>; 3],
        measure: impl Fn(&str, f32) -> (f32, f32),
    ) -> Option<Self> {
        let Key { screen, scale, .. } = key;
        let mut size = (screen[1] / 2160.).clamp(0.72, 1.1) * scale;
        let mut widths = [[0.; 6]; 3];
        let mut labels = [[0.; 6]; 3];
        let mut totals = [0.; 3];
        let mut body = 0.0f32;
        let mut head = 0.;
        let mut pad = 0.;
        let mut step = 0.;
        for _ in 0..4 {
            let (u, line) = measure("0", size);
            if u <= 0. || line <= 0. {
                return None;
            }
            pad = u * 0.85;
            step = (line * 1.18).ceil();
            head = (u * 9.4).max(measure("1%", size * 0.86).0 + measure("888.8", size).0 + u);
            body = 0.;
            for (i, row) in rows.iter().enumerate() {
                totals[i] = 0.;
                for (j, cell) in row.iter().enumerate() {
                    let lw = if cell.0.is_empty() {
                        0.
                    } else {
                        let (prefix, name) = split_label(cell.0);
                        let width = Label::find(name).map_or_else(
                            || measure(cell.0, size).0,
                            |label| {
                                let prefix_w = if prefix.is_empty() {
                                    0.
                                } else {
                                    measure(prefix, size).0
                                };
                                prefix_w + label.width(labels::height(line)) as f32
                            },
                        );
                        width + 0.55 * u
                    };
                    labels[i][j] = lw;
                    widths[i][j] = lw + measure(cell.2, size).0;
                    totals[i] += widths[i][j];
                }
                body = body.max(totals[i] + (row.len() - 1) as f32 * u * 1.25);
            }
            let ratio = (screen[0] - 24.) / (head + body + 4. * pad);
            if ratio >= 1. {
                break;
            }
            size *= ratio * 0.97;
        }
        let width = head + body + 4. * pad;
        let top = step * 0.18;
        let height = top * 2. + step * 3.;

        if width > screen[0] || height > screen[1] {
            return None;
        }
        Some(Self {
            key,
            size,
            widths,
            labels,
            totals,
            body,
            head,
            pad,
            step,
            width,
            top,
            height,
        })
    }
}

fn split_label(text: &str) -> (&str, &str) {
    text.strip_prefix("RPM  ")
        .map_or(("", text), |s| ("RPM  ", s))
}

#[derive(Default)]
pub struct Panel {
    labels: Labels,
    pub hardware: Hardware,
    last: Option<(Hardware, bool)>,
    rows: [Vec<Cell>; 3],
    layout: Option<Layout>,
    digits: crate::digits::Digits,
    script: Reading,
    report: Report,
    generation: u64,
}
impl Panel {
    pub fn update(&mut self, script: Reading, report: Report, generation: u64) {
        self.script = script;
        self.report = report;
        self.generation = generation;
    }
    fn refresh_rows(&mut self, mem: bool) {
        if self.last != Some((self.hardware, mem)) {
            self.rows = cells(self.hardware, mem);
            self.last = Some((self.hardware, mem));
        }
    }
    pub fn draw(&mut self, s: &Overlay, now: Instant, style: Style) -> Choice {
        let display = present::choose(now, self.script, self.report, self.generation);
        if s.width < 320. || s.height < 160. {
            return display;
        }
        self.refresh_rows(style.memory_temp);
        let rows = &self.rows;
        let key = Key {
            screen: [s.width, s.height],
            scale: style.scale,
            mem: style.memory_temp,
            unit: s.measure("0", 1.),
        };
        if self.layout.as_ref().is_none_or(|x| x.key != key) {
            self.layout = Layout::build(key, rows, |text, size| s.measure(text, size));
        }
        let Some(Layout {
            size,
            widths,
            labels,
            totals,
            body,
            head,
            pad,
            step,
            width,
            top,
            height,
            ..
        }) = self.layout
        else {
            return display;
        };
        let r = display.value;
        let shown = display.shown;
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
        let split = (x + head + 2. * pad).round();
        let base = (y + top).round();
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
        let (main, low) = numbers(r, now);
        let extra = shown.filter(|_| main != "—").map(|v| format!("({v})"));
        let bar = step * 2.;
        let extra_w = if extra.is_some() {
            (head * 0.44).round()
        } else {
            0.
        };
        let main_w = head - extra_w;
        let height = (bar * 0.67).min(main_w / (0.58 * main.len().max(1) as f32));
        if !self.digits.draw(
            s,
            &main,
            [left + main_w * 0.5, base + bar * 0.48],
            [main_w * 0.95, height],
            WHITE,
        ) {
            area(left, base, main_w, bar).text(&main, size * 2.08, WHITE, 1);
        }
        if let Some(value) = extra {
            area(left + main_w, base, extra_w, bar).text(&value, size, MINT, 1);
        }
        let low_y = base + bar;
        let low_w = s.measure("1%", size * 0.86).0;
        let label_x = left + pad * 0.24;
        let gap = pad * 0.5;
        area(label_x, low_y, low_w, step).text("1%", size * 0.86, SOFT, 0);
        area(
            label_x + low_w + gap,
            low_y,
            head - pad * 0.48 - low_w - gap,
            step,
        )
        .text(&low, size, GOLD, 2);
        for (i, row) in rows.iter().enumerate() {
            let gap = (body - totals[i]) / (row.len() - 1) as f32;
            let mut cursor = split + pad;
            let top = base + step * i as f32;
            for (j, Cell(label, value, _, color)) in row.iter().enumerate() {
                let lw = labels[i][j];
                let w = widths[i][j];
                let (prefix, name) = split_label(label);
                if let Some(run) = Label::find(name) {
                    let prefix_w = if prefix.is_empty() {
                        0.
                    } else {
                        s.measure(prefix, size).0
                    };
                    if !prefix.is_empty() {
                        area(cursor, top, prefix_w, step).text(prefix, size, *color, 0);
                    }
                    let x = cursor + prefix_w;
                    let h = labels::height(s.measure("0", size).1);
                    if !self
                        .labels
                        .draw(s, run, [x, top + (step - h as f32) * 0.5], h, *color)
                    {
                        area(x, top, lw - prefix_w, step).text(run.fallback(), size, *color, 0);
                    }
                } else {
                    area(cursor, top, lw, step).text(label, size, *color, 0);
                }
                area(cursor + lw, top, w - lw, step).text(value, size, WHITE, 2);
                cursor += w + gap;
            }
        }
        display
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
    fn numbers_only_and_expiry() {
        let t = std::time::Instant::now();
        let mut r = Reading::default();
        assert_eq!(numbers(r, t), ("—".into(), "—".into()));
        r.low = Some(41.2);
        r.rate = 58.1;
        r.rate_at = Some(t);
        r.low_at = Some(t);
        r.coverage = Some(42.);
        r.paused = true;
        assert_eq!(
            numbers(r, t + std::time::Duration::from_secs(1)),
            ("58".into(), "41.2".into())
        );
        assert_eq!(
            numbers(r, t + std::time::Duration::from_millis(1500)),
            ("—".into(), "—".into())
        );
    }
    #[test]
    fn inset_is_bounded() {
        assert_eq!(origin(1920., 700., 12., 90., true), 1118.);
        assert_eq!(origin(1080., 100., 12., 2160., false), 968.);
        assert_eq!(origin(1080., 100., 12., 2160., true), 12.);
    }
    #[test]
    fn stock_font_never_measures_han_labels() {
        let rows = cells(Hardware::default(), true);
        let mut names = vec![];
        for cell in rows.iter().flatten().filter(|c| !c.0.is_ascii()) {
            let (_, name) = split_label(cell.0);
            assert!(Label::find(name).is_some());
            names.push(name);
        }
        assert_eq!(
            names,
            ["热点", "显存温度", "显存", "内存", "前部", "底部", "后顶"]
        );
        let measure = |s: &str, k: f32| {
            assert!(s.chars().all(|ch| ch.is_ascii() || ch == '°'));
            (s.chars().count() as f32 * 14. * k, 30. * k)
        };
        let layout = Layout::build(
            Key {
                screen: [3840., 2160.],
                scale: 1.,
                mem: true,
                unit: measure("0", 1.),
            },
            &rows,
            measure,
        )
        .unwrap();
        assert!(layout.labels[0][2] >= 96.);
        assert!(layout.labels[2][0] >= 48. + 70.);
    }
    #[test]
    fn viewport_matrix_and_stable_columns() {
        let mut panel = Panel::default();
        let measure = |s: &str, size: f32| {
            (
                s.chars()
                    .map(|c| if c.is_ascii() { 14.0 } else { 24.0 })
                    .sum::<f32>()
                    * size,
                28. * size,
            )
        };
        for mem in [false, true] {
            panel.refresh_rows(mem);
            let first = panel.rows[0].as_ptr();
            panel.refresh_rows(mem);
            assert_eq!(first, panel.rows[0].as_ptr());
            for screen in [
                [800., 600.],
                [1280., 720.],
                [1920., 1080.],
                [2560., 1440.],
                [3840., 2160.],
                [5120., 1440.],
            ] {
                for scale in [0.60, 1., 1.50] {
                    let key = Key {
                        screen,
                        scale,
                        mem,
                        unit: measure("0", 1.),
                    };
                    let layout = Layout::build(key, &panel.rows, measure).unwrap();
                    assert!(layout.totals.iter().all(|v| *v < layout.body));
                    for far in [false, true] {
                        for offset in [0., 120., 3840.] {
                            for (axis, extent) in
                                [(screen[0], layout.width), (screen[1], layout.height)]
                            {
                                let pos = origin(axis, extent, 12., offset, far);
                                assert!(pos >= 0. && pos + extent <= axis + 0.01);
                            }
                        }
                    }
                }
            }
        }
        panel.hardware.gpu = Some(100);
        panel.refresh_rows(false);
        assert_eq!(panel.rows[0][0].1, "100%");
    }
}
