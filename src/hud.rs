use crate::{
    metrics::{Reading, WINDOW},
    sensors::Hardware,
};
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
pub fn draw(s: &Overlay, r: Reading, h: Hardware, corner: u32, debug: Option<&str>) {
    let mut size = (s.height / 1490.).clamp(0.52, 1.65);
    let width = 72.;
    let estimate = s.measure("0", size).0 * width;
    if estimate > s.width - 36. {
        size *= (s.width - 36.) / estimate;
    }
    let (u, line) = s.measure("0", size);
    if u <= 0. || line <= 0. || size <= 0. {
        return;
    }
    let w = u * width;
    let step = line * 1.28;
    let height = step * if debug.is_some() { 4.35 } else { 3.35 };
    let pad = 12. * size;
    let x = if corner % 2 == 1 {
        s.width - pad - w
    } else {
        pad
    };
    let y = if corner >= 2 {
        s.height - height - pad
    } else {
        pad
    };
    s.rect(x, y, w, height, [0.035, 0.064, 0.105, 0.84], 7. * size);
    let text = |col: f32, row: u8, txt: &str, color, align| {
        s.text(
            x + col * u,
            y + line * 0.32 + step * row as f32,
            txt,
            size,
            color,
            align,
        );
    };
    let label = |c, row, t: &str, color| text(c, row, t, color, 0);
    let value = |end, row, t: String| text(end, row, &t, WHITE, 2);
    label(1., 0, "GPU", MINT);
    value(9., 0, int(h.gpu, "%"));
    value(15., 0, int(h.edge, "C"));
    label(16., 0, "HOT", SOFT);
    value(24., 0, int(h.hot, "C"));
    value(34., 0, int(h.clock, "MHz"));
    value(41., 0, int(h.watts, "W"));
    label(46., 0, "CPU", MINT);
    value(57., 0, int(h.cpu, "%"));
    value(70., 0, int(h.package, "C"));
    label(1., 1, "RPM", SOFT);
    for (col, end, name, i) in [
        (6., 15., "GPU", 0),
        (18., 28., "CPU", 1),
        (31., 43., "FRONT", 4),
        (45., 57., "BASE", 3),
        (59., 70., "OUT", 2),
    ] {
        label(col, 1, name, SOFT);
        value(end, 1, int(h.rpm[i], ""));
    }
    label(1., 2, if r.paused { "WAIT" } else { "TICK/s" }, GOLD);
    value(14., 2, num((r.rate > 0.).then_some(r.rate), ""));
    label(16., 2, "1%", SOFT);
    value(25., 2, num(r.low, ""));
    label(27., 2, "0.1%", SOFT);
    value(39., 2, num(r.tail, ""));
    label(41., 2, "VRAM", MINT);
    value(55., 2, num(h.vram, "GiB"));
    label(57., 2, "RAM", MINT);
    value(70., 2, num(h.ram, "GiB"));
    if let Some(log) = debug {
        let st = r.stats;
        let info = format!(
            "{}/{}  COV {}  GAP {}  NR {}  R {}:{}  LOG {}",
            r.count,
            WINDOW,
            num(st.coverage(), "%"),
            st.gaps,
            st.unready,
            st.resets,
            st.reason.unwrap_or("-"),
            log
        );
        let scale = size.min(size * (w - 2. * u) / s.measure(&info, size).0);
        s.text(x + u, y + line * 0.32 + step * 3., &info, scale, SOFT, 0);
    }
}
