//! The finer colour tools: tone curves (all channels, then red, green and blue) and hue, saturation and lightness by
//! colour.

/// A tone curve: points (in, out) 0..=1 from left to right, the first at 0 and the last at 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve(pub Vec<(f32, f32)>);

impl Default for Curve {
    fn default() -> Curve {
        Curve(vec![(0.0, 0.0), (1.0, 1.0)])
    }
}

/// Points on a curve no closer than this.
const APART: f32 = 0.03;

impl Curve {
    pub fn is_identity(&self) -> bool {
        self.0.iter().all(|(x, y)| x == y)
    }

    /// A point added at `x`, on the curve as it is; its index (the one there already, if it would be too close).
    pub fn add(&mut self, x: f32) -> usize {
        if let Some(i) = self.0.iter().position(|p| (p.0 - x).abs() < APART) {
            return i;
        }
        let y = self.at(x);
        let i = self.0.iter().position(|p| p.0 > x).unwrap_or(self.0.len());
        self.0.insert(i, (x, y));
        i
    }

    /// Point `i` moved; the ends only up and down, the others between their neighbours.
    pub fn move_to(&mut self, i: usize, x: f32, y: f32) {
        let last = self.0.len() - 1;
        let x = if i == 0 {
            0.0
        } else if i == last {
            1.0
        } else {
            let (lo, hi) = (self.0[i - 1].0 + APART, self.0[i + 1].0 - APART);
            x.max(lo).min(hi.max(lo))
        };
        self.0[i] = (x, y.clamp(0.0, 1.0));
    }

    /// Point `i` taken away (the ends stay).
    pub fn remove(&mut self, i: usize) {
        if i > 0 && i + 1 < self.0.len() {
            self.0.remove(i);
        }
    }

    /// Smooth through the points, never past them between two (a monotone cubic).
    pub fn at(&self, x: f32) -> f32 {
        let p = &self.0;
        let n = p.len();
        let k = p.iter().position(|q| q.0 > x).unwrap_or(n - 1).clamp(1, n - 1) - 1;
        let slope = |i: usize| (p[i + 1].1 - p[i].1) / (p[i + 1].0 - p[i].0).max(1e-4);
        let tangent = |i: usize| {
            if i == 0 {
                return slope(0);
            }
            if i == n - 1 {
                return slope(n - 2);
            }
            let (a, b) = (slope(i - 1), slope(i));
            if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
        };
        let w = (p[k + 1].0 - p[k].0).max(1e-4);
        let t = ((x - p[k].0) / w).clamp(0.0, 1.0);
        let (t2, t3) = (t * t, t * t * t);
        // (an end's tangent no steeper than three times its piece, or it would pass the points)
        let s = slope(k);
        let calm = |m: f32| if s == 0.0 { 0.0 } else { (m / s).clamp(0.0, 3.0) * s };
        let y = (2.0 * t3 - 3.0 * t2 + 1.0) * p[k].1
            + (t3 - 2.0 * t2 + t) * w * calm(tangent(k))
            + (3.0 * t2 - 2.0 * t3) * p[k + 1].1
            + (t3 - t2) * w * calm(tangent(k + 1));
        y.clamp(0.0, 1.0)
    }
}

/// All channels together, red, green, blue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curves(pub [Curve; 4]);

/// The curves as tables, read between their steps.
pub(crate) struct Tables([Vec<f32>; 3]);

const STEPS: usize = 1024;

impl Curves {
    pub fn is_identity(&self) -> bool {
        self.0.iter().all(Curve::is_identity)
    }

    pub(crate) fn tables(&self) -> Option<Tables> {
        (!self.is_identity())
            .then(|| Tables([1, 2, 3].map(|c| (0..=STEPS).map(|i| self.0[c].at(self.0[0].at(i as f32 / STEPS as f32))).collect())))
    }
}

impl Tables {
    pub fn apply(&self, v: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|c| {
            let x = v[c].clamp(0.0, 1.0) * STEPS as f32;
            let i = (x as usize).min(STEPS - 1);
            self.0[c][i] + (self.0[c][i + 1] - self.0[c][i]) * (x - i as f32)
        })
    }
}

/// The hues (degrees) changed by themselves: red, orange, yellow, green, aqua, blue, purple, magenta.
pub const HUES: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 225.0, 270.0, 315.0];

/// Each of [`HUES`]' hue, saturation and lightness, −1..=1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsl(pub [[f32; 3]; 8]);

impl Hsl {
    pub fn is_identity(&self) -> bool {
        *self == Hsl::default()
    }

    /// The change at `hue`: between its two neighbours'.
    fn at(&self, hue: f32) -> [f32; 3] {
        let i = HUES.iter().rposition(|h| *h <= hue).unwrap_or(0);
        let next = (i + 1) % 8;
        let end = if next == 0 { 360.0 } else { HUES[next] };
        let t = (hue - HUES[i]) / (end - HUES[i]);
        let t = t * t * (3.0 - 2.0 * t);
        [0, 1, 2].map(|k| self.0[i][k] * (1.0 - t) + self.0[next][k] * t)
    }

    pub(crate) fn apply(&self, v: [f32; 3]) -> [f32; 3] {
        let v = v.map(|c| c.clamp(0.0, 1.0));
        let (max, min) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
        let c = max - min;
        if c < 1e-4 {
            return v;
        }
        let hue = if max == v[0] {
            ((v[1] - v[2]) / c).rem_euclid(6.0)
        } else if max == v[1] {
            (v[2] - v[0]) / c + 2.0
        } else {
            (v[0] - v[1]) / c + 4.0
        } * 60.0;
        let [dh, ds, dl] = self.at(hue % 360.0);
        // (greys have hardly a hue: left alone, or their noise would show)
        let much = (c / 0.15).min(1.0);
        let hue = (hue + dh * 30.0 * much).rem_euclid(360.0) / 60.0;
        let mid = (max + min) / 2.0;
        let sat = c / (1.0 - (2.0 * mid - 1.0).abs()).max(1e-4);
        let sat = (sat * (1.0 + ds * much)).clamp(0.0, 1.0);
        let d = dl * 0.5 * much * sat.min(1.0);
        let mid = if d > 0.0 { mid + (1.0 - mid) * d } else { mid * (1.0 + d) };
        let c = sat * (1.0 - (2.0 * mid - 1.0).abs());
        let x = c * (1.0 - (hue % 2.0 - 1.0).abs());
        let rgb = match hue as u32 {
            0 => [c, x, 0.0],
            1 => [x, c, 0.0],
            2 => [0.0, c, x],
            3 => [0.0, x, c],
            4 => [x, 0.0, c],
            _ => [c, 0.0, x],
        };
        rgb.map(|v| v + mid - c / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_goes_through_its_points_and_never_back() {
        let mut c = Curve::default();
        assert!((c.at(0.3) - 0.3).abs() < 1e-3);
        let i = c.add(0.25);
        c.move_to(i, 0.25, 0.1);
        let i = c.add(0.7);
        c.move_to(i, 0.7, 0.95);
        assert!((c.at(0.25) - 0.1).abs() < 1e-3 && (c.at(0.7) - 0.95).abs() < 1e-3);
        let y: Vec<f32> = (0..=200).map(|i| c.at(i as f32 / 200.0)).collect();
        assert!(y.windows(2).all(|w| w[1] >= w[0] - 1e-4));
        c.remove(0);
        assert_eq!(c.0.len(), 4);
        c.remove(1);
        assert_eq!(c.0.len(), 3);
    }

    #[test]
    fn hsl_changes_its_own_colour_only() {
        let mut h = Hsl::default();
        h.0[5][1] = -1.0;
        let blue = h.apply([0.2, 0.35, 0.8]);
        assert!(blue[2] - blue[0] < 0.2, "{blue:?}");
        let red = h.apply([0.8, 0.2, 0.2]);
        assert!((red[0] - 0.8).abs() < 1e-3 && (red[1] - 0.2).abs() < 1e-3);
        // nothing changed is nothing done, whatever the colour
        for v in [[0.1, 0.5, 0.9], [0.9, 0.8, 0.1], [0.6, 0.1, 0.7], [1.0, 1.0, 0.98]] {
            let o = Hsl::default().apply(v);
            assert!((0..3).all(|i| (o[i] - v[i]).abs() < 1e-3), "{v:?} {o:?}");
        }
    }
}
