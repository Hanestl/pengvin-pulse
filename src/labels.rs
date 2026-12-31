//! Fixed Chinese HUD artwork, independent of the host font atlas.
use pengvin_mod::overlay::Overlay;

const SIDE: usize = 64;
const ALPHA: &[u8; 16 * SIDE * SIDE] = include_bytes!("labels.alpha");
// Whole label runs in the same order as scripts/labels.py, not a font.
const RUNS: [(&str, &str); 7] = [
    ("热点", "HOT"),
    ("显存温度", "MEM"),
    ("显存", "VRAM"),
    ("内存", "RAM"),
    ("前部", "IN"),
    ("底部", "BTM"),
    ("后顶", "OUT"),
];

#[derive(Clone, Copy)]
pub struct Label(usize);
impl Label {
    pub fn find(name: &str) -> Option<Self> {
        RUNS.iter().position(|(text, _)| *text == name).map(Self)
    }
    pub fn fallback(self) -> &'static str {
        RUNS[self.0].1
    }
    fn cols(self) -> usize {
        RUNS[self.0].0.chars().count()
    }
    pub fn width(self, height: u32) -> u32 {
        height * self.cols() as u32
    }
    fn alpha(self) -> &'static [u8] {
        let first: usize = RUNS[..self.0].iter().map(|(s, _)| s.chars().count()).sum();
        &ALPHA[first * SIDE * SIDE..(first + self.cols()) * SIDE * SIDE]
    }
    // Area resampling at the final pixel size only on a layout change.
    fn pixels(self, h: u32) -> Vec<u8> {
        let src = self.alpha();
        let stride = self.cols() * SIDE;
        let n = h as usize;
        let w = n * self.cols();
        let mut rgba = vec![255; w * n * 4];
        for y in 0..n {
            for x in 0..w {
                let (left, top) = (x * SIDE, y * SIDE);
                let (right, bottom) = (left + SIDE, top + SIDE);
                let mut sum = 0;
                for row in top / n..bottom.div_ceil(n) {
                    let dy = bottom.min((row + 1) * n) - top.max(row * n);
                    for col in left / n..right.div_ceil(n) {
                        let dx = right.min((col + 1) * n) - left.max(col * n);
                        sum += usize::from(src[row * stride + col]) * dx * dy;
                    }
                }
                rgba[4 * (w * y + x) + 3] = ((sum + SIDE * SIDE / 2) / (SIDE * SIDE)) as u8;
            }
        }
        rgba
    }
}

pub fn height(line: f32) -> u32 {
    (line * 0.80).round().clamp(1., 64.) as u32
}

#[derive(Default)]
pub struct Labels([Option<(u32, u32)>; RUNS.len()]);
impl Labels {
    pub fn draw(
        &mut self,
        s: &Overlay,
        label: Label,
        pos: [f32; 2],
        height: u32,
        color: [f32; 4],
    ) -> bool {
        let slot = &mut self.0[label.0];
        let w = label.width(height);
        if let Some((id, h)) = *slot
            && h != height
        {
            s.canvas_destroy(id);
            *slot = None;
        }
        if slot.is_none() {
            let Some(id) = s.canvas_create(w, height) else {
                return false;
            };
            if !s.canvas_update(id, &label.pixels(height), 4 * w) {
                s.canvas_destroy(id);
                return false;
            }
            *slot = Some((id, height));
        }
        let Some((id, _)) = *slot else { return false };
        if s.canvas_draw(
            id,
            pos[0].round(),
            pos[1].round(),
            w as f32,
            height as f32,
            color,
        ) {
            return true;
        }
        s.canvas_destroy(id);
        *slot = None;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_artwork_at_all_sizes() {
        for h in [9, 12, 16, 24, 30, 44, 64] {
            let mut seen = std::collections::HashSet::new();
            for (name, _) in RUNS {
                let r = Label::find(name).unwrap();
                let p = r.pixels(h);
                assert_eq!(p.len(), (r.width(h) * h * 4) as usize);
                let alpha: Vec<_> = p.as_chunks::<4>().0.iter().map(|c| c[3]).collect();
                assert!(alpha.contains(&0) && alpha.iter().any(|x| *x > 150));
                assert!(r.fallback().is_ascii());
                assert!(seen.insert(alpha));
            }
        }
    }
}
