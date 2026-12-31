//! Tabular numeral outlines in a 64 × 100 em box. Rasterize at the final pixel
//! size instead of stretching a small atlas. Coordinates are absolute; a negative
//! x starts a quadratic segment (control x = -x); consecutive contours use parity.
use pengvin_mod::overlay::Overlay;
type Point = (i16, i16);
const ZERO: &[Point] = &[
    (32, 0),
    (-63, 0),
    (63, 50),
    (-63, 100),
    (32, 100),
    (-1, 100),
    (1, 50),
    (-1, 0),
    (32, 0),
];
const INNER: &[Point] = &[
    (32, 15),
    (-18, 15),
    (18, 50),
    (-18, 85),
    (32, 85),
    (-46, 85),
    (46, 50),
    (-46, 15),
    (32, 15),
];
const ONE: &[Point] = &[
    (10, 19),
    (35, 2),
    (48, 2),
    (48, 98),
    (31, 98),
    (31, 23),
    (10, 37),
    (10, 19),
];
const TWO: &[Point] = &[
    (3, 98),
    (3, 85),
    (33, 51),
    (-45, 38),
    (45, 29),
    (-45, 15),
    (32, 15),
    (-18, 15),
    (18, 32),
    (2, 32),
    (-2, 0),
    (32, 0),
    (-62, 0),
    (62, 28),
    (-62, 43),
    (45, 61),
    (25, 83),
    (62, 83),
    (62, 98),
    (3, 98),
];
const THREE: &[Point] = &[
    (2, 28),
    (-4, 0),
    (32, 0),
    (-61, 0),
    (61, 26),
    (-61, 42),
    (47, 48),
    (-63, 52),
    (63, 71),
    (-63, 100),
    (32, 100),
    (-2, 100),
    (1, 71),
    (18, 71),
    (-19, 85),
    (32, 85),
    (-46, 85),
    (46, 70),
    (-46, 56),
    (29, 56),
    (22, 56),
    (22, 42),
    (30, 42),
    (-44, 42),
    (44, 28),
    (-44, 15),
    (32, 15),
    (-20, 15),
    (18, 28),
    (2, 28),
];
const FOUR: &[Point] = &[
    (1, 76),
    (1, 62),
    (36, 2),
    (55, 2),
    (55, 61),
    (64, 61),
    (64, 76),
    (55, 76),
    (55, 98),
    (39, 98),
    (39, 76),
    (1, 76),
];
const TRI: &[Point] = &[(18, 61), (39, 61), (39, 24), (18, 61)];
const FIVE: &[Point] = &[
    (5, 54),
    (9, 2),
    (59, 2),
    (59, 17),
    (23, 17),
    (21, 40),
    (-26, 35),
    (36, 35),
    (-63, 35),
    (63, 66),
    (-63, 100),
    (32, 100),
    (-4, 100),
    (2, 72),
    (19, 72),
    (-20, 85),
    (32, 85),
    (-46, 85),
    (46, 67),
    (-46, 49),
    (32, 49),
    (-23, 49),
    (19, 57),
    (5, 54),
];
const SIX: &[Point] = &[
    (61, 26),
    (45, 26),
    (-43, 15),
    (33, 15),
    (-17, 15),
    (17, 47),
    (-23, 36),
    (37, 36),
    (-63, 36),
    (63, 67),
    (-63, 100),
    (33, 100),
    (-1, 100),
    (1, 53),
    (-1, 0),
    (33, 0),
    (-58, 0),
    (61, 26),
];
const BOWL: &[Point] = &[
    (33, 50),
    (-19, 50),
    (19, 67),
    (-19, 85),
    (33, 85),
    (-47, 85),
    (47, 67),
    (-47, 50),
    (33, 50),
];
const SEVEN: &[Point] = &[
    (2, 2),
    (62, 2),
    (62, 16),
    (28, 98),
    (10, 98),
    (44, 18),
    (2, 18),
    (2, 2),
];
const EIGHT: &[Point] = &[
    (32, 0),
    (-60, 0),
    (60, 26),
    (-60, 41),
    (48, 47),
    (-63, 53),
    (63, 71),
    (-63, 100),
    (32, 100),
    (-1, 100),
    (1, 71),
    (-1, 53),
    (16, 47),
    (-4, 41),
    (4, 26),
    (-4, 0),
    (32, 0),
];
const UPPER: &[Point] = &[
    (32, 14),
    (-20, 14),
    (20, 28),
    (-20, 41),
    (32, 41),
    (-44, 41),
    (44, 28),
    (-44, 14),
    (32, 14),
];
const LOWER: &[Point] = &[
    (32, 55),
    (-18, 55),
    (18, 70),
    (-18, 86),
    (32, 86),
    (-46, 86),
    (46, 70),
    (-46, 55),
    (32, 55),
];
const FORMS: [&[&[Point]]; 10] = [
    &[ZERO, INNER],
    &[ONE],
    &[TWO],
    &[THREE],
    &[FOUR, TRI],
    &[FIVE],
    &[SIX, BOWL],
    &[SEVEN],
    &[EIGHT, UPPER, LOWER],
    &[SIX, BOWL],
];

fn mask(d: usize, w: usize, h: usize) -> Vec<u8> {
    let mut edges = Vec::new();
    for path in FORMS[d] {
        let mut prev = (path[0].0 as f32, path[0].1 as f32);
        let mut points = path[1..].iter();
        while let Some(&(x, y)) = points.next() {
            if x >= 0 {
                let end = (x as f32, y as f32);
                edges.push((prev, end));
                prev = end;
                continue;
            }
            let &(ex, ey) = points.next().unwrap();
            let (sx, sy) = prev;
            for i in 1..=16 {
                let t = i as f32 / 16.;
                let u = 1. - t;
                let p = (
                    u * u * sx - 2. * u * t * x as f32 + t * t * ex as f32,
                    u * u * sy + 2. * u * t * y as f32 + t * t * ey as f32,
                );
                edges.push((prev, p));
                prev = p;
            }
        }
    }
    let mut alpha = vec![0f32; w * h];
    let mut xs = Vec::with_capacity(8);
    for line in 0..h * 8 {
        let y = (line as f32 + 0.5) * 100. / (8 * h) as f32;
        xs.clear();
        for &((x0, y0), (x1, y1)) in &edges {
            if (y0 > y) != (y1 > y) {
                xs.push((x0 + (y - y0) * (x1 - x0) / (y1 - y0)) * w as f32 / 64.);
            }
        }
        xs.sort_unstable_by(f32::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            let (left, right) = (pair[0], pair[1]);
            for x in left.floor() as usize..w.min(right.ceil() as usize) {
                alpha[line / 8 * w + x] += right.min(x as f32 + 1.) - left.max(x as f32);
            }
        }
    }
    if d == 9 {
        alpha.reverse();
    }
    alpha
        .into_iter()
        .map(|a| (a * 255. / 8.).round() as u8)
        .collect()
}

#[derive(Default)]
pub struct Digits {
    canvas: Option<u32>,
    size: (usize, usize),
    rgba: Vec<u8>,
    text: String,
    cache: Vec<Option<Vec<u8>>>,
}
impl Digits {
    pub fn draw(
        &mut self,
        s: &Overlay,
        text: &str,
        center: [f32; 2],
        bounds: [f32; 2],
        color: [f32; 4],
    ) -> bool {
        if text.is_empty() || text.len() > 4 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let n = text.len();
        let h = (bounds[1].min(128.)).floor() as usize;
        let gap = (h / 9).max(1);
        let w = ((h * 64 + 50) / 100)
            .min((bounds[0].floor() as usize).saturating_sub((n - 1) * gap) / n);
        if h < 9 || w < 5 {
            return false;
        }
        let width = w * n + gap * (n - 1);
        let dims = (width as u32, h as u32);
        if (w, h) != self.size {
            self.cache = vec![None; 10];
            self.size = (w, h);
            self.text.clear();
        }
        if self.rgba.len() != width * h * 4 || self.canvas.is_none() || self.text.len() != n {
            if let Some(old) = self.canvas.take() {
                s.canvas_destroy(old);
            }
            self.canvas = s.canvas_create(dims.0, dims.1);
            self.text.clear();
            self.rgba.resize(width * h * 4, 0);
        }
        let Some(id) = self.canvas else {
            return false;
        };
        if self.text != text {
            self.rgba.fill(0);
            for (i, b) in text.bytes().enumerate() {
                let d = (b - b'0') as usize;
                let shape = self.cache[d].get_or_insert_with(|| mask(d, w, h));
                for (row, scan) in shape.chunks_exact(w).enumerate() {
                    let start = 4 * (width * row + i * (w + gap));
                    for (px, &a) in self.rgba[start..start + 4 * w]
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(scan)
                    {
                        px.copy_from_slice(&[255, 255, 255, a]);
                    }
                }
            }
            if !s.canvas_update(id, &self.rgba, dims.0 * 4) {
                s.canvas_destroy(id);
                self.canvas = None;
                return false;
            }
            self.text.clear();
            self.text.push_str(text);
        }
        let ok = s.canvas_draw(
            id,
            (center[0] - width as f32 * 0.5).round(),
            (center[1] - h as f32 * 0.5).round(),
            width as f32,
            h as f32,
            color,
        );
        if !ok {
            s.canvas_destroy(id);
            self.canvas = None;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glyph_sanity() {
        for h in [10, 16, 23, 42, 70, 120] {
            let w = h * 64 / 100;
            for d in 0..10 {
                let a = mask(d, w, h);
                assert_eq!(a.len(), w * h);
                let ink = a.iter().map(|&v| v as f32).sum::<f32>() / (255. * (w * h) as f32);
                assert!((0.16..0.72).contains(&ink));
                assert!(a.contains(&255));
                assert!(a.contains(&0));
            }
        }
    }
    #[test]
    fn correct_holes() {
        for d in [0, 6, 8, 9] {
            let a = mask(d, 64, 100);
            let y = match d {
                0 => 50,
                6 => 67,
                _ => 28,
            };
            assert_eq!(a[y * 64 + 32], 0);
            assert_eq!(a[y * 64 + 10], 255);
        }
    }
}
