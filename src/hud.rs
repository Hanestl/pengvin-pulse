use crate::metrics::{Reading, WINDOW};
use pengvin_mod::overlay::Overlay;

const MINT: [f32; 4] = [0.40, 0.90, 0.79, 1.0];
const WHITE: [f32; 4] = [0.95, 0.97, 1.0, 1.0];
const MUTED: [f32; 4] = [0.66, 0.74, 0.82, 1.0];

pub fn draw(s: &Overlay, r: Reading) {
    let size = (s.height / 1080.0).clamp(0.65, 2.0);
    let (unit, h) = s.measure("0", size);
    if unit <= 0.0 || h <= 0.0 {
        return;
    }
    let w = unit * 36.0;
    let x = (s.width - w - 16.0 * size).max(0.0);
    let y = 16.0 * size;
    s.rect(x, y, w, h * 3.3, [0.035, 0.065, 0.105, 0.88], 7.0 * size);
    let label = |col: f32, row: f32, text: &str, color, align| {
        s.text(x + col * unit, y + row * h, text, size, color, align);
    };
    label(1.0, 0.38, "PULSE", MINT, 0);
    label(9.0, 0.38, "TICK/s", MUTED, 0);
    let number = |x: Option<f64>| x.map_or_else(|| "--".into(), |v| format!("{v:.1}"));
    label(
        21.0,
        0.38,
        &number((r.count > 0).then_some(r.rate)),
        WHITE,
        2,
    );
    label(23.0, 0.38, "1%", MUTED, 0);
    label(35.0, 0.38, &number(r.low), [1.0, 0.80, 0.48, 1.0], 2);
    label(1.0, 1.68, "SCRIPT INTERVALS", MUTED, 0);
    label(35.0, 1.68, &format!("{} / {}", r.count, WINDOW), WHITE, 2);
    s.rect(
        x + unit,
        y + 2.95 * h,
        34.0 * unit,
        2.0 * size,
        [0.28, 0.37, 0.45, 0.65],
        size,
    );
    if r.count > 0 {
        s.rect(
            x + unit,
            y + 2.95 * h,
            34.0 * unit * r.count as f32 / WINDOW as f32,
            2.0 * size,
            MINT,
            size,
        );
    }
}
