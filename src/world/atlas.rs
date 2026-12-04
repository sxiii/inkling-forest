//! Procedural foliage texture atlas: 2048x2048, 4x4 tiles of 512px.
//!
//! Painted on the CPU at startup (needles, leaves, grass, ferns, shrubs,
//! twigs, forest litter) plus far-tree impostors rasterized from the real
//! mid-LOD tree meshes so distant cards match the trees they replace.

use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};

use super::mesh::{MeshOut, kind};

pub const ATLAS: usize = 2048;
pub const TILE: usize = 512;
pub const PER_ROW: usize = 4;
const INSET: f32 = 6.0;
pub const MIP_LEVELS: u32 = 7;

pub mod tile {
    pub const SPRUCE_SPRAY: usize = 0;
    pub const PINE_TUFT: usize = 1;
    pub const BIRCH_LEAVES: usize = 2;
    pub const GRASS: usize = 3;
    pub const FERN: usize = 4;
    pub const BILBERRY: usize = 5;
    pub const DEAD_TWIGS: usize = 6;
    pub const LITTER: usize = 7;
    /// Side impostor for species s = IMPOSTOR_SIDE + s, top = IMPOSTOR_TOP + s.
    pub const IMPOSTOR_SIDE: usize = 8;
    pub const IMPOSTOR_TOP: usize = 12;
}

/// Atlas uv rect (u0, v0, u1, v1) of a tile, inset to avoid mip bleeding.
pub fn tile_rect(t: usize) -> [f32; 4] {
    let x0 = (t % PER_ROW * TILE) as f32 + INSET;
    let y0 = (t / PER_ROW * TILE) as f32 + INSET;
    let s = TILE as f32 - 2.0 * INSET;
    let a = ATLAS as f32;
    [x0 / a, y0 / a, (x0 + s) / a, (y0 + s) / a]
}

/// Sub-rect of a tile; (fu0, fv0, fu1, fv1) are fractions of the tile.
pub fn sub_rect(t: usize, f: [f32; 4]) -> [f32; 4] {
    let r = tile_rect(t);
    let w = r[2] - r[0];
    let h = r[3] - r[1];
    [
        r[0] + w * f[0],
        r[1] + h * f[1],
        r[0] + w * f[2],
        r[1] + h * f[3],
    ]
}

pub struct Atlas {
    /// Straight (non-premultiplied) rgba, sRGB-authored colour.
    pub px: Vec<[f32; 4]>,
}

type C3 = [f32; 3];

fn jit(rng: &mut SmallRng, c: C3, amt: f32) -> C3 {
    let k = 1.0 + (rng.random::<f32>() - 0.5) * 2.0 * amt;
    let h = (rng.random::<f32>() - 0.5) * amt * 0.5;
    [
        (c[0] * k * (1.0 + h)).clamp(0.0, 1.0),
        (c[1] * k).clamp(0.0, 1.0),
        (c[2] * k * (1.0 - h)).clamp(0.0, 1.0),
    ]
}

fn mix(a: C3, b: C3, t: f32) -> C3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

impl Atlas {
    pub fn new() -> Self {
        Atlas {
            px: vec![[0.0; 4]; ATLAS * ATLAS],
        }
    }

    #[inline]
    fn blend(&mut self, t: usize, x: i32, y: i32, c: C3, a: f32) {
        if a <= 0.0
            || x < INSET as i32
            || y < INSET as i32
            || x >= (TILE as f32 - INSET) as i32
            || y >= (TILE as f32 - INSET) as i32
        {
            return;
        }
        let gx = t % PER_ROW * TILE + x as usize;
        let gy = t / PER_ROW * TILE + y as usize;
        let d = &mut self.px[gy * ATLAS + gx];
        let na = a + d[3] * (1.0 - a);
        for i in 0..3 {
            d[i] = (c[i] * a + d[i] * d[3] * (1.0 - a)) / na.max(1e-6);
        }
        d[3] = na;
    }

    /// Anti-aliased tapered capsule from p0 (radius r0) to p1 (radius r1).
    /// `shade` darkens one side to fake roundness.
    #[allow(clippy::too_many_arguments)]
    pub fn capsule(
        &mut self,
        t: usize,
        p0: (f32, f32),
        p1: (f32, f32),
        r0: f32,
        r1: f32,
        c: C3,
        shade: f32,
    ) {
        let minx = (p0.0.min(p1.0) - r0.max(r1) - 1.0).floor() as i32;
        let maxx = (p0.0.max(p1.0) + r0.max(r1) + 1.0).ceil() as i32;
        let miny = (p0.1.min(p1.1) - r0.max(r1) - 1.0).floor() as i32;
        let maxy = (p0.1.max(p1.1) + r0.max(r1) + 1.0).ceil() as i32;
        let dx = p1.0 - p0.0;
        let dy = p1.1 - p0.1;
        let l2 = (dx * dx + dy * dy).max(1e-6);
        let l = l2.sqrt();
        for y in miny..=maxy {
            for x in minx..=maxx {
                let px = x as f32 + 0.5 - p0.0;
                let py = y as f32 + 0.5 - p0.1;
                let h = ((px * dx + py * dy) / l2).clamp(0.0, 1.0);
                let ex = px - dx * h;
                let ey = py - dy * h;
                let d = (ex * ex + ey * ey).sqrt();
                let r = r0 + (r1 - r0) * h;
                let cov = (r - d + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let side = (ex * -dy + ey * dx) / l / r.max(0.5);
                    let k = 1.0 - shade * (0.5 + 0.5 * side.clamp(-1.0, 1.0));
                    self.blend(t, x, y, [c[0] * k, c[1] * k, c[2] * k], cov);
                }
            }
        }
    }

    /// Pointed leaf from `base` along `ang` (radians, screen space, y down).
    #[allow(clippy::too_many_arguments)]
    pub fn leaf(
        &mut self,
        t: usize,
        base: (f32, f32),
        ang: f32,
        len: f32,
        width: f32,
        c: C3,
        pointy: f32,
    ) {
        let (s, co) = ang.sin_cos();
        let r = len.max(width) + 2.0;
        let cx = base.0 + co * len * 0.5;
        let cy = base.1 + s * len * 0.5;
        for y in (cy - r).floor() as i32..=(cy + r).ceil() as i32 {
            for x in (cx - r).floor() as i32..=(cx + r).ceil() as i32 {
                let px = x as f32 + 0.5 - base.0;
                let py = y as f32 + 0.5 - base.1;
                let along = (px * co + py * s) / len;
                let across = -px * s + py * co;
                if !(0.0..=1.0).contains(&along) {
                    continue;
                }
                // ovate profile: widest at ~35%, pointed tip
                let prof = (std::f32::consts::PI * along.powf(0.75))
                    .sin()
                    .max(0.0)
                    .powf(pointy);
                let hw = width * 0.5 * prof;
                let cov = (hw - across.abs() + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let rib = (across.abs() / hw.max(0.5)).clamp(0.0, 1.0);
                    let k = if across > 0.0 { 0.84 } else { 1.0 }
                        * (0.9 + 0.18 * rib)
                        * (1.06 - 0.12 * along);
                    let rib_light = if across.abs() < 0.9 { 1.15 } else { 1.0 };
                    self.blend(
                        t,
                        x,
                        y,
                        [
                            c[0] * k * rib_light,
                            c[1] * k * rib_light,
                            c[2] * k * rib_light,
                        ],
                        cov,
                    );
                }
            }
        }
    }

    pub fn disc(&mut self, t: usize, c0: (f32, f32), r: f32, c: C3, alpha: f32) {
        for y in (c0.1 - r - 1.0) as i32..=(c0.1 + r + 1.0) as i32 {
            for x in (c0.0 - r - 1.0) as i32..=(c0.0 + r + 1.0) as i32 {
                let d = ((x as f32 + 0.5 - c0.0).powi(2) + (y as f32 + 0.5 - c0.1).powi(2)).sqrt();
                let cov = (r - d + 0.5).clamp(0.0, 1.0) * alpha;
                let k = 1.0 - 0.3 * (d / r.max(0.5)).clamp(0.0, 1.0);
                self.blend(t, x, y, [c[0] * k, c[1] * k, c[2] * k], cov);
            }
        }
    }

    /// Twig with needles on both sides.
    #[allow(clippy::too_many_arguments)]
    fn needled_twig(
        &mut self,
        rng: &mut SmallRng,
        t: usize,
        p0: (f32, f32),
        p1: (f32, f32),
        r: f32,
        nlen: f32,
        step: f32,
        col: C3,
        fresh: C3,
    ) {
        let dx = p1.0 - p0.0;
        let dy = p1.1 - p0.1;
        let l = (dx * dx + dy * dy).sqrt().max(1e-3);
        let ang = dy.atan2(dx);
        self.capsule(t, p0, p1, r, r * 0.5, [0.30, 0.22, 0.14], 0.3);
        let n = (l / step) as usize;
        for i in 0..n {
            let h = (i as f32 + rng.random::<f32>()) / n as f32;
            let p = (p0.0 + dx * h, p0.1 + dy * h);
            let tip = h > 0.82 && rng.random::<f32>() < 0.55;
            let c = if tip {
                jit(rng, fresh, 0.12)
            } else {
                jit(rng, col, 0.16)
            };
            let ln = nlen * (1.0 - 0.35 * h) * (0.8 + 0.4 * rng.random::<f32>());
            for side in [-1.0f32, 1.0] {
                let a = ang + side * (0.75 + 0.5 * rng.random::<f32>());
                let e = (p.0 + a.cos() * ln, p.1 + a.sin() * ln);
                self.capsule(t, p, e, 1.25, 0.8, c, 0.35);
            }
            if rng.random::<f32>() < 0.5 {
                let a = ang + (rng.random::<f32>() - 0.5) * 0.6;
                let e = (p.0 + a.cos() * ln * 0.8, p.1 + a.sin() * ln * 0.8);
                self.capsule(t, p, e, 1.2, 0.8, c, 0.35);
            }
        }
    }

    fn paint_spruce(&mut self, rng: &mut SmallRng) {
        let t = tile::SPRUCE_SPRAY;
        let col = [0.13, 0.23, 0.10];
        let fresh = [0.27, 0.40, 0.15];
        let x0 = 14.0;
        let x1 = 498.0;
        let main_end = (x1, 250.0 + 6.0);
        self.needled_twig(rng, t, (x0, 256.0), main_end, 4.0, 18.0, 3.2, col, fresh);
        let mut side = 1.0f32;
        let shoots = 15;
        for i in 0..shoots {
            let h = 0.06 + i as f32 / shoots as f32 * 0.86;
            let env = 215.0 * (1.0 - h).powf(0.55) * (h * 6.0).min(1.0);
            let bx = x0 + (x1 - x0) * h;
            let a = -side * (0.85 + rng.random::<f32>() * 0.3);
            let len = env * (0.85 + 0.25 * rng.random::<f32>());
            let e = (bx + a.cos() * len, 256.0 + a.sin() * len);
            self.needled_twig(rng, t, (bx, 256.0), e, 2.4, 15.0, 3.4, col, fresh);
            // secondary shoots
            for k in 0..3 {
                let hh = 0.25 + k as f32 * 0.22;
                let sp = (bx + (e.0 - bx) * hh, 256.0 + (e.1 - 256.0) * hh);
                let s2 = if k % 2 == 0 { 1.0 } else { -1.0 };
                let a2 = a + s2 * 0.8;
                let l2 = len * 0.32 * (1.0 - hh * 0.5);
                let e2 = (sp.0 + a2.cos() * l2, sp.1 + a2.sin() * l2);
                self.needled_twig(rng, t, sp, e2, 1.5, 12.0, 3.6, col, fresh);
            }
            side = -side;
        }
    }

    fn paint_pine(&mut self, rng: &mut SmallRng) {
        let t = tile::PINE_TUFT;
        let base = (256.0, 500.0);
        let top = (256.0, 300.0);
        self.capsule(t, base, top, 7.0, 5.0, [0.36, 0.25, 0.16], 0.35);
        for _ in 0..340 {
            let h = rng.random::<f32>();
            let p = (256.0 + (rng.random::<f32>() - 0.5) * 6.0, 300.0 + h * 110.0);
            let a =
                -std::f32::consts::FRAC_PI_2 + (rng.random::<f32>() - 0.5) * 2.0 * (1.2 + 0.9 * h);
            let ln = (150.0 + rng.random::<f32>() * 70.0) * (1.0 - 0.35 * h);
            let bend = (rng.random::<f32>() - 0.5) * 0.25;
            let m = (p.0 + a.cos() * ln * 0.5, p.1 + a.sin() * ln * 0.5);
            let e = (
                m.0 + (a + bend).cos() * ln * 0.5,
                m.1 + (a + bend).sin() * ln * 0.5,
            );
            let c = {
                let r = rng.random::<f32>();
                jit(rng, mix([0.20, 0.30, 0.15], [0.32, 0.40, 0.22], r), 0.12)
            };
            self.capsule(t, p, m, 1.6, 1.4, c, 0.3);
            self.capsule(t, m, e, 1.4, 0.7, c, 0.3);
        }
        self.disc(t, top, 7.0, [0.48, 0.36, 0.22], 1.0);
    }

    fn paint_birch(&mut self, rng: &mut SmallRng) {
        let t = tile::BIRCH_LEAVES;
        for k in 0..5 {
            let mut p = (
                110.0 + k as f32 * 72.0 + (rng.random::<f32>() - 0.5) * 30.0,
                12.0,
            );
            let mut ang = std::f32::consts::FRAC_PI_2 + (rng.random::<f32>() - 0.5) * 0.7;
            let mut i = 0;
            while p.1 < 470.0 && i < 40 {
                let step = 22.0;
                let np = (p.0 + ang.cos() * step, p.1 + ang.sin() * step);
                self.capsule(
                    t,
                    p,
                    np,
                    2.2 - i as f32 * 0.03,
                    1.8 - i as f32 * 0.03,
                    [0.28, 0.17, 0.12],
                    0.3,
                );
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let la = ang + side * (0.9 + rng.random::<f32>() * 0.5);
                let pet = (np.0 + la.cos() * 6.0, np.1 + la.sin() * 6.0);
                self.capsule(t, np, pet, 1.0, 0.8, [0.30, 0.30, 0.14], 0.2);
                let c = {
                    let r = rng.random::<f32>();
                    jit(rng, mix([0.30, 0.42, 0.12], [0.44, 0.54, 0.18], r), 0.14)
                };
                self.leaf(
                    t,
                    pet,
                    la + side * -0.4 + 0.3,
                    34.0 + rng.random::<f32>() * 14.0,
                    24.0 + rng.random::<f32>() * 8.0,
                    c,
                    0.8,
                );
                if rng.random::<f32>() < 0.45 {
                    let la2 = ang - side * (0.9 + rng.random::<f32>() * 0.5);
                    let c2 = jit(rng, [0.34, 0.46, 0.14], 0.15);
                    self.leaf(t, np, la2, 30.0 + rng.random::<f32>() * 10.0, 21.0, c2, 0.8);
                }
                ang += (rng.random::<f32>() - 0.5) * 0.25;
                ang = ang.clamp(0.9, 2.25);
                p = np;
                i += 1;
            }
        }
    }

    fn paint_grass(&mut self, rng: &mut SmallRng) {
        let t = tile::GRASS;
        for _ in 0..85 {
            let mut p = (256.0 + (rng.random::<f32>() - 0.5) * 150.0, 506.0);
            let mut ang = -std::f32::consts::FRAC_PI_2 + (rng.random::<f32>() - 0.5) * 0.9;
            let len = 190.0 + rng.random::<f32>() * 290.0;
            let curl = (rng.random::<f32>() - 0.5) * 0.12;
            let dry = rng.random::<f32>() < 0.22;
            let c = if dry {
                jit(rng, [0.55, 0.50, 0.30], 0.12)
            } else {
                {
                    let r = rng.random::<f32>();
                    jit(rng, mix([0.26, 0.36, 0.13], [0.40, 0.46, 0.19], r), 0.12)
                }
            };
            let segs = 6;
            let w0 = 4.5 + rng.random::<f32>() * 2.0;
            for s in 0..segs {
                let f0 = s as f32 / segs as f32;
                let f1 = (s + 1) as f32 / segs as f32;
                let np = (
                    p.0 + ang.cos() * len / segs as f32,
                    p.1 + ang.sin() * len / segs as f32,
                );
                self.capsule(
                    t,
                    p,
                    np,
                    w0 * (1.0 - f0 * 0.85),
                    w0 * (1.0 - f1 * 0.85),
                    mix(c, [c[0] * 1.15, c[1] * 1.12, c[2]], f1),
                    0.4,
                );
                p = np;
                ang += curl * (1.0 + s as f32);
            }
        }
    }

    fn paint_fern(&mut self, rng: &mut SmallRng) {
        let t = tile::FERN;
        let n = 30;
        let mut p = (256.0, 504.0);
        let mut ang = -std::f32::consts::FRAC_PI_2;
        let step = 470.0 / n as f32;
        for i in 0..n {
            let h = i as f32 / n as f32;
            let np = (p.0 + ang.cos() * step, p.1 + ang.sin() * step);
            self.capsule(
                t,
                p,
                np,
                3.0 * (1.0 - h * 0.7),
                3.0 * (1.0 - (h + 1.0 / n as f32) * 0.7),
                [0.30, 0.38, 0.14],
                0.3,
            );
            if h > 0.12 {
                let plen = 200.0
                    * ((h - 0.12) / 0.88 * std::f32::consts::PI).sin().powf(0.6)
                    * (1.0 - h * 0.3);
                for side in [-1.0f32, 1.0] {
                    let pa = ang + side * 1.25;
                    let lobes = (plen / 9.0) as usize;
                    let c = jit(rng, [0.22, 0.38, 0.11], 0.1);
                    let pe = (np.0 + pa.cos() * plen, np.1 + pa.sin() * plen);
                    self.capsule(t, np, pe, 1.4, 0.6, c, 0.2);
                    for l in 0..lobes {
                        let f = l as f32 / lobes.max(1) as f32;
                        let lp = (np.0 + pa.cos() * plen * f, np.1 + pa.sin() * plen * f);
                        let ll = 16.0 * (1.0 - f * 0.8);
                        self.leaf(t, lp, pa - 1.2, ll, ll * 0.55, c, 0.9);
                        self.leaf(t, lp, pa + 1.2, ll, ll * 0.55, c, 0.9);
                    }
                }
            }
            ang += 0.018;
            p = np;
        }
    }

    fn paint_bilberry(&mut self, rng: &mut SmallRng) {
        let t = tile::BILBERRY;
        for _ in 0..26 {
            let mut p = (256.0 + (rng.random::<f32>() - 0.5) * 200.0, 506.0);
            let mut ang = -std::f32::consts::FRAC_PI_2 + (rng.random::<f32>() - 0.5) * 1.2;
            let segs = 8 + (rng.random::<f32>() * 6.0) as usize;
            for s in 0..segs {
                let np = (p.0 + ang.cos() * 28.0, p.1 + ang.sin() * 28.0);
                self.capsule(t, p, np, 2.0, 1.6, [0.30, 0.40, 0.18], 0.3);
                if s > 2 {
                    for side in [-1.0f32, 1.0] {
                        let c = if rng.random::<f32>() < 0.08 {
                            jit(rng, [0.45, 0.28, 0.14], 0.1)
                        } else {
                            jit(rng, [0.22, 0.38, 0.13], 0.14)
                        };
                        self.leaf(
                            t,
                            np,
                            ang + side * 1.0,
                            20.0 + rng.random::<f32>() * 6.0,
                            13.0,
                            c,
                            0.7,
                        );
                    }
                    if rng.random::<f32>() < 0.12 {
                        self.disc(t, (np.0 + 6.0, np.1 + 8.0), 5.0, [0.12, 0.14, 0.28], 1.0);
                    }
                }
                ang += (rng.random::<f32>() - 0.5) * 0.6;
                p = np;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn twig_rec(
        &mut self,
        rng: &mut SmallRng,
        t: usize,
        p: (f32, f32),
        ang: f32,
        len: f32,
        r: f32,
        depth: u32,
    ) {
        let e = (p.0 + ang.cos() * len, p.1 + ang.sin() * len);
        self.capsule(t, p, e, r, r * 0.6, jit(rng, [0.33, 0.29, 0.25], 0.1), 0.35);
        if rng.random::<f32>() < 0.25 {
            self.disc(
                t,
                (p.0 + (e.0 - p.0) * 0.5, p.1 + (e.1 - p.1) * 0.5),
                3.0 + rng.random::<f32>() * 4.0,
                [0.55, 0.58, 0.46],
                0.9,
            );
        }
        if depth == 0 {
            return;
        }
        let n = 3;
        for i in 0..n {
            let h = 0.3 + i as f32 * 0.25;
            let sp = (p.0 + (e.0 - p.0) * h, p.1 + (e.1 - p.1) * h);
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let da = 0.6 + rng.random::<f32>() * 0.4;
            self.twig_rec(rng, t, sp, ang + side * da, len * 0.45, r * 0.6, depth - 1);
        }
    }

    fn paint_twigs(&mut self, rng: &mut SmallRng) {
        let t = tile::DEAD_TWIGS;
        self.twig_rec(rng, t, (14.0, 256.0), 0.0, 470.0, 5.0, 3);
    }

    fn paint_litter(&mut self, rng: &mut SmallRng) {
        let t = tile::LITTER;
        // moss patches
        for _ in 0..40 {
            let c = (
                40.0 + rng.random::<f32>() * 432.0,
                40.0 + rng.random::<f32>() * 432.0,
            );
            let col = jit(rng, [0.24, 0.32, 0.10], 0.15);
            for _ in 0..30 {
                let o = (
                    c.0 + (rng.random::<f32>() - 0.5) * 50.0,
                    c.1 + (rng.random::<f32>() - 0.5) * 50.0,
                );
                self.disc(
                    t,
                    o,
                    4.0 + rng.random::<f32>() * 5.0,
                    jit(rng, col, 0.1),
                    0.85,
                );
            }
        }
        // fallen needles
        for _ in 0..1800 {
            let p = (
                20.0 + rng.random::<f32>() * 472.0,
                20.0 + rng.random::<f32>() * 472.0,
            );
            let a = rng.random::<f32>() * std::f32::consts::TAU;
            let l = 8.0 + rng.random::<f32>() * 10.0;
            let c = {
                let r = rng.random::<f32>();
                jit(rng, mix([0.42, 0.30, 0.17], [0.30, 0.22, 0.13], r), 0.12)
            };
            self.capsule(
                t,
                p,
                (p.0 + a.cos() * l, p.1 + a.sin() * l),
                1.1,
                0.9,
                c,
                0.2,
            );
        }
        // dead leaves + cones
        for _ in 0..40 {
            let p = (
                30.0 + rng.random::<f32>() * 452.0,
                30.0 + rng.random::<f32>() * 452.0,
            );
            let c = jit(rng, [0.55, 0.42, 0.18], 0.2);
            self.leaf(
                t,
                p,
                rng.random::<f32>() * std::f32::consts::TAU,
                26.0,
                18.0,
                c,
                0.8,
            );
        }
        for _ in 0..10 {
            let p = (
                40.0 + rng.random::<f32>() * 432.0,
                40.0 + rng.random::<f32>() * 432.0,
            );
            self.leaf(
                t,
                p,
                rng.random::<f32>() * std::f32::consts::TAU,
                40.0,
                18.0,
                [0.36, 0.24, 0.14],
                0.5,
            );
        }
    }

    pub fn paint_all(&mut self) {
        let mut rng = SmallRng::seed_from_u64(0xA71A5);
        self.paint_spruce(&mut rng);
        self.paint_pine(&mut rng);
        self.paint_birch(&mut rng);
        self.paint_grass(&mut rng);
        self.paint_fern(&mut rng);
        self.paint_bilberry(&mut rng);
        self.paint_twigs(&mut rng);
        self.paint_litter(&mut rng);
    }

    #[inline]
    fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        let x = ((uv[0] * ATLAS as f32) as usize).min(ATLAS - 1);
        let y = ((uv[1] * ATLAS as f32) as usize).min(ATLAS - 1);
        self.px[y * ATLAS + x]
    }

    /// Rasterize a tree mesh orthographically into an impostor tile.
    /// `top == false`: side view (x right, y up), else top view (x, z).
    /// The mesh is fitted to the tile with `half_w` (x/z extent) and `height`.
    pub fn raster_impostor(
        &mut self,
        t: usize,
        mesh: &MeshOut,
        half_w: f32,
        height: f32,
        top: bool,
    ) {
        let s = TILE as f32 - 2.0 * INSET;
        let n = TILE;
        let mut depth = vec![f32::NEG_INFINITY; n * n];
        let mut out = vec![[0.0f32; 4]; n * n];
        let proj = |p: [f32; 3]| -> (f32, f32, f32) {
            if top {
                (
                    INSET + (p[0] / half_w * 0.5 + 0.5) * s,
                    INSET + (p[2] / half_w * 0.5 + 0.5) * s,
                    p[1],
                )
            } else {
                (
                    INSET + (p[0] / half_w * 0.5 + 0.5) * s,
                    INSET + (1.0 - p[1] / height) * s,
                    p[2],
                )
            }
        };
        for tri in mesh.indices.chunks(3) {
            let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            let k = mesh.uv2[ids[0]][0].round();
            let pr: Vec<(f32, f32, f32)> = ids.iter().map(|&i| proj(mesh.positions[i])).collect();
            let minx = pr
                .iter()
                .map(|p| p.0)
                .fold(f32::MAX, f32::min)
                .floor()
                .max(0.0) as i32;
            let maxx = pr
                .iter()
                .map(|p| p.0)
                .fold(f32::MIN, f32::max)
                .ceil()
                .min(n as f32 - 1.0) as i32;
            let miny = pr
                .iter()
                .map(|p| p.1)
                .fold(f32::MAX, f32::min)
                .floor()
                .max(0.0) as i32;
            let maxy = pr
                .iter()
                .map(|p| p.1)
                .fold(f32::MIN, f32::max)
                .ceil()
                .min(n as f32 - 1.0) as i32;
            let area = (pr[1].0 - pr[0].0) * (pr[2].1 - pr[0].1)
                - (pr[2].0 - pr[0].0) * (pr[1].1 - pr[0].1);
            if area.abs() < 1e-6 {
                continue;
            }
            for y in miny..=maxy {
                for x in minx..=maxx {
                    let px = x as f32 + 0.5;
                    let py = y as f32 + 0.5;
                    let w0 =
                        ((pr[1].0 - px) * (pr[2].1 - py) - (pr[2].0 - px) * (pr[1].1 - py)) / area;
                    let w1 =
                        ((pr[2].0 - px) * (pr[0].1 - py) - (pr[0].0 - px) * (pr[2].1 - py)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = pr[0].2 * w0 + pr[1].2 * w1 + pr[2].2 * w2;
                    let idx = y as usize * n + x as usize;
                    if z <= depth[idx] {
                        continue;
                    }
                    let lerp4 = |a: [f32; 4], b: [f32; 4], c: [f32; 4]| -> [f32; 4] {
                        [
                            a[0] * w0 + b[0] * w1 + c[0] * w2,
                            a[1] * w0 + b[1] * w1 + c[1] * w2,
                            a[2] * w0 + b[2] * w1 + c[2] * w2,
                            a[3] * w0 + b[3] * w1 + c[3] * w2,
                        ]
                    };
                    let col = lerp4(
                        mesh.colors[ids[0]],
                        mesh.colors[ids[1]],
                        mesh.colors[ids[2]],
                    );
                    let nn = |i: usize| -> [f32; 4] {
                        let v = mesh.normals[i];
                        [v[0], v[1], v[2], 0.0]
                    };
                    let nrm = lerp4(nn(ids[0]), nn(ids[1]), nn(ids[2]));
                    let mut c = [col[0], col[1], col[2]];
                    if k == kind::FOLIAGE {
                        let uv = |i: usize| -> [f32; 4] {
                            let v = mesh.uvs[i];
                            [v[0], v[1], 0.0, 0.0]
                        };
                        let u = lerp4(uv(ids[0]), uv(ids[1]), uv(ids[2]));
                        let tex = self.sample([u[0], u[1]]);
                        if tex[3] < 0.5 {
                            continue;
                        }
                        c = [c[0] * tex[0], c[1] * tex[1], c[2] * tex[2]];
                    } else {
                        // bark is shaded procedurally in the shader; approximate here
                        let b = if k == kind::BIRCH_BARK {
                            [0.78, 0.76, 0.72]
                        } else {
                            [0.36, 0.30, 0.26]
                        };
                        c = [c[0].sqrt() * b[0], c[1].sqrt() * b[1], c[2].sqrt() * b[2]];
                    }
                    let lit = col[3] * (0.80 + 0.20 * nrm[1].clamp(-1.0, 1.0));
                    depth[idx] = z;
                    out[idx] = [
                        (c[0] * lit).clamp(0.0, 1.0),
                        (c[1] * lit).clamp(0.0, 1.0),
                        (c[2] * lit).clamp(0.0, 1.0),
                        1.0,
                    ];
                }
            }
        }
        let ox = t % PER_ROW * TILE;
        let oy = t / PER_ROW * TILE;
        for y in 0..n {
            for x in 0..n {
                self.px[(oy + y) * ATLAS + ox + x] = out[y * n + x];
            }
        }
    }

    /// Fill transparent texels with the tile's mean opaque colour (prevents dark
    /// fringes when filtering), then build sRGB8 mips with alpha-coverage
    /// preservation. Returns the concatenated mip chain.
    pub fn build_mips(&mut self) -> Vec<u8> {
        for t in 0..PER_ROW * PER_ROW {
            let ox = t % PER_ROW * TILE;
            let oy = t / PER_ROW * TILE;
            let mut sum = [0.0f64; 3];
            let mut cnt = 0.0f64;
            for y in 0..TILE {
                for x in 0..TILE {
                    let p = self.px[(oy + y) * ATLAS + ox + x];
                    if p[3] > 0.5 {
                        for i in 0..3 {
                            sum[i] += p[i] as f64;
                        }
                        cnt += 1.0;
                    }
                }
            }
            let avg = if cnt > 0.0 {
                [
                    (sum[0] / cnt) as f32,
                    (sum[1] / cnt) as f32,
                    (sum[2] / cnt) as f32,
                ]
            } else {
                [0.2, 0.3, 0.1]
            };
            for y in 0..TILE {
                for x in 0..TILE {
                    let p = &mut self.px[(oy + y) * ATLAS + ox + x];
                    if p[3] < 0.02 {
                        *p = [avg[0], avg[1], avg[2], 0.0];
                    }
                }
            }
        }

        let coverage = |px: &[[f32; 4]], size: usize, tile: usize, t: usize, scale: f32| -> f32 {
            let ox = t % PER_ROW * tile;
            let oy = t / PER_ROW * tile;
            let mut c = 0usize;
            for y in 0..tile {
                for x in 0..tile {
                    if px[(oy + y) * size + ox + x][3] * scale >= 0.5 {
                        c += 1;
                    }
                }
            }
            c as f32 / (tile * tile) as f32
        };
        let target: Vec<f32> = (0..16)
            .map(|t| coverage(&self.px, ATLAS, TILE, t, 1.0))
            .collect();

        let to_u8 = |px: &[[f32; 4]], out: &mut Vec<u8>| {
            for p in px {
                for v in p {
                    out.push((v.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
            }
        };
        let mut data = Vec::new();
        to_u8(&self.px, &mut data);
        let mut level = self.px.clone();
        let mut size = ATLAS;
        for _ in 1..MIP_LEVELS {
            let ns = size / 2;
            let mut next = vec![[0.0f32; 4]; ns * ns];
            for y in 0..ns {
                for x in 0..ns {
                    let mut acc = [0.0f32; 4];
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let p = level[(y * 2 + dy) * size + x * 2 + dx];
                        let w = p[3] + 1e-4;
                        acc[0] += p[0] * w;
                        acc[1] += p[1] * w;
                        acc[2] += p[2] * w;
                        acc[3] += w;
                    }
                    next[y * ns + x] = [
                        acc[0] / acc[3],
                        acc[1] / acc[3],
                        acc[2] / acc[3],
                        (acc[3] - 4e-4) / 4.0,
                    ];
                }
            }
            let tile = ns / PER_ROW;
            for (t, &target_coverage) in target.iter().enumerate() {
                let (mut lo, mut hi) = (0.5f32, 4.0f32);
                for _ in 0..12 {
                    let mid = 0.5 * (lo + hi);
                    if coverage(&next, ns, tile, t, mid) < target_coverage {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let s = 0.5 * (lo + hi);
                let ox = t % PER_ROW * tile;
                let oy = t / PER_ROW * tile;
                for y in 0..tile {
                    for x in 0..tile {
                        let p = &mut next[(oy + y) * ns + ox + x];
                        p[3] = (p[3] * s).min(1.0);
                    }
                }
            }
            to_u8(&next, &mut data);
            level = next;
            size = ns;
        }
        data
    }
}
