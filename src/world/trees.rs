//! Procedural tree species (Norway spruce, Scots pine, silver birch).
//! Each species/variant is built at two detail levels from the same seed so
//! the mid LOD keeps the silhouette of the full tree.

use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};

use super::atlas::{sub_rect, tile, tile_rect};
use super::mesh::{MeshOut, V3, add, cross, kind, lerp3, mul, norm, sub};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    Spruce = 0,
    Pine = 1,
    Birch = 2,
}

pub const SPECIES: [Species; 3] = [Species::Spruce, Species::Pine, Species::Birch];
pub const VARIANTS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    Full,
    Mid,
}

pub struct TreeModel {
    pub mesh: MeshOut,
    pub half_w: f32,
    pub height: f32,
}

fn rf(rng: &mut SmallRng) -> f32 {
    rng.random::<f32>()
}

fn sn(rng: &mut SmallRng) -> f32 {
    rng.random::<f32>() * 2.0 - 1.0
}

/// Shading normal for a foliage card: mostly "away from the crown axis", so
/// a crown of flat cards lights like a volume.
fn crown_normal(p: V3, crown_center: V3, card_n: V3) -> V3 {
    let o = sub(p, crown_center);
    let o = [o[0], o[1] * 0.6 + 0.35, o[2]];
    let o = norm(o);
    let cn = if card_n[1] < 0.0 {
        mul(card_n, -1.0)
    } else {
        card_n
    };
    norm(add(mul(o, 0.75), mul(cn, 0.25)))
}

#[allow(clippy::too_many_arguments)]
fn foliage(
    m: &mut MeshOut,
    center: V3,
    u: V3,
    v: V3,
    rect: [f32; 4],
    tint: f32,
    ao: f32,
    crown: V3,
) {
    let cn = norm(cross(u, v));
    let hu = mul(u, 0.5);
    let hv = mul(v, 0.5);
    let corners = [
        sub(sub(center, hu), hv),
        sub(add(center, hu), hv),
        add(add(center, hu), hv),
        add(sub(center, hu), hv),
    ];
    let ns = [
        crown_normal(corners[0], crown, cn),
        crown_normal(corners[1], crown, cn),
        crown_normal(corners[2], crown, cn),
        crown_normal(corners[3], crown, cn),
    ];
    m.card(
        center,
        u,
        v,
        rect,
        [tint, tint, tint * 0.95, ao.clamp(0.08, 1.0)],
        kind::FOLIAGE,
        0.0,
        ns,
    );
}

#[allow(clippy::too_many_arguments)]
fn trunk(
    m: &mut MeshOut,
    rng: &mut SmallRng,
    h: f32,
    r0: f32,
    sides: usize,
    lean: V3,
    color: impl Fn(f32) -> [f32; 3],
    birch: bool,
) {
    let segs = (h / 1.6).ceil() as usize + 2;
    let mut path = Vec::new();
    let mut radii = Vec::new();
    let wob = [sn(rng) * 0.15, sn(rng) * 0.15];
    for i in 0..=segs {
        let y = -0.5 + (h + 0.5) * i as f32 / segs as f32;
        let t = (y / h).clamp(0.0, 1.0);
        let off = mul(lean, t * t * h);
        let w = (t * 9.0 + wob[0] * 10.0).sin() * wob[1];
        path.push([off[0] + w, y, off[2] + w * 0.7]);
        let flare = 1.0 + 0.55 * (-(y.max(0.0)) * 2.2).exp();
        radii.push((r0 * (1.0 - t).powf(0.85) * flare).max(0.012));
    }
    let k = if birch { kind::BIRCH_BARK } else { kind::BARK };
    m.tube(
        &path,
        &radii,
        sides,
        |i, _| {
            let y = path[i][1];
            let c = color(y / h);
            let ao = (0.45 + 0.55 * (y / h).clamp(0.0, 1.0)).min(1.0);
            [c[0], c[1], c[2], ao]
        },
        k,
        1.0,
        true,
    );
}

/// Point on the trunk axis at height y (matches `trunk` lean).
fn axis_at(lean: V3, h: f32, y: f32) -> V3 {
    let t = (y / h).clamp(0.0, 1.0);
    let off = mul(lean, t * t * h);
    [off[0], y, off[2]]
}

fn branch(m: &mut MeshOut, path: &[V3], r0: f32, color: [f32; 3], sides: usize, birch: bool) {
    let n = path.len();
    let radii: Vec<f32> = (0..n)
        .map(|i| r0 * (1.0 - 0.75 * i as f32 / (n - 1) as f32))
        .collect();
    let k = if birch { kind::BIRCH_BARK } else { kind::BARK };
    m.tube(
        path,
        &radii,
        sides,
        |_, _| [color[0], color[1], color[2], 0.55],
        k,
        1.0,
        false,
    );
}

fn build_spruce(rng: &mut SmallRng, h: f32, detail: Detail) -> MeshOut {
    let mut m = MeshOut::default();
    let full = detail == Detail::Full;
    let lean = [sn(rng) * 0.015, 0.0, sn(rng) * 0.015];
    let r0 = 0.019 * h + 0.05;
    trunk(
        &mut m,
        rng,
        h,
        r0,
        if full { 10 } else { 5 },
        lean,
        |_| [0.62, 0.52, 0.46],
        false,
    );
    let crown_base = h * (0.16 + 0.1 * rf(rng));
    let crown = [0.0, h * 0.45, 0.0];
    let spray = tile_rect(tile::SPRUCE_SPRAY);
    let twigs = tile_rect(tile::DEAD_TWIGS);

    // dead lower twigs
    let mut y = 1.4;
    while y < crown_base {
        let n = if full { 4 } else { 2 };
        for _ in 0..n {
            let a = rf(rng) * std::f32::consts::TAU;
            let d = [a.cos(), -0.25 - 0.2 * rf(rng), a.sin()];
            let len = 0.8 + 1.0 * rf(rng);
            let base = axis_at(lean, h, y);
            let c = add(base, mul(d, len * 0.5));
            let side = norm(cross(d, [0.0, 1.0, 0.0]));
            foliage(
                &mut m,
                c,
                mul(norm(d), len),
                mul(side, len * 0.5),
                twigs,
                0.9,
                0.4,
                crown,
            );
        }
        y += if full { 0.45 } else { 1.0 };
    }

    // live whorls
    let step = if full { 0.42 } else { 0.95 };
    let mut y = crown_base;
    let mut whorl = 0;
    while y < h - 0.5 {
        let t = (y - crown_base) / (h - crown_base);
        let per = if full { 7 } else { 5 };
        let base = axis_at(lean, h, y);
        for b in 0..per {
            let yaw =
                b as f32 / per as f32 * std::f32::consts::TAU + whorl as f32 * 2.4 + sn(rng) * 0.35;
            let len = (0.26 * h * (1.0 - t).powf(0.92) + 0.35) * (0.85 + 0.3 * rf(rng));
            let out = [yaw.cos(), 0.0, yaw.sin()];
            let droop = 0.16 * len * (1.0 - t * 0.7);
            let p0 = base;
            let p1 = add(add(base, mul(out, len * 0.55)), [0.0, -droop, 0.0]);
            let p2 = add(
                add(base, mul(out, len)),
                [0.0, -droop * 0.6 + 0.06 * len, 0.0],
            );
            if full {
                branch(
                    &mut m,
                    &[p0, p1, p2],
                    0.035 + 0.012 * len,
                    [0.45, 0.38, 0.32],
                    3,
                    false,
                );
            }
            let side = [-out[2], 0.0, out[0]];
            let cards = if full {
                ((len / 0.55) as usize).max(2)
            } else {
                ((len / 1.5) as usize).max(1)
            };
            let csize = if full { 1.1f32 } else { 2.1 };
            for c in 0..cards {
                let f = (c as f32 + 0.6) / cards as f32;
                let p = if f < 0.55 {
                    lerp3(p0, p1, f / 0.55)
                } else {
                    lerp3(p1, p2, (f - 0.55) / 0.45)
                };
                let clen = (len * 0.55).clamp(0.5, 1.4) * csize;
                let roll = sn(rng) * 0.45;
                let w_axis = norm(add(mul(side, roll.cos()), [0.0, roll.sin() - 0.25, 0.0]));
                let along = norm(add(out, [0.0, -0.15 + 0.3 * f, 0.0]));
                let ao = (0.25 + 0.75 * f.powf(0.7)) * (0.55 + 0.45 * t) + 0.05;
                let tint = 0.88 + 0.22 * rf(rng) + 0.12 * t;
                foliage(
                    &mut m,
                    add(p, mul(along, clen * 0.15)),
                    mul(along, clen),
                    mul(w_axis, clen * 1.0),
                    spray,
                    tint,
                    ao,
                    crown,
                );
                if full && rf(rng) < 0.8 {
                    // hanging secondary spray
                    let hang = norm(add(mul(along, 0.3), [0.0, -1.0, 0.0]));
                    foliage(
                        &mut m,
                        add(p, mul(hang, clen * 0.3)),
                        mul(hang, clen * 0.7),
                        mul(side, clen * 0.55),
                        sub_rect(tile::SPRUCE_SPRAY, [0.0, 0.1, 0.8, 0.9]),
                        tint * 0.95,
                        ao * 0.85,
                        crown,
                    );
                }
            }
        }
        whorl += 1;
        y += step * (0.85 + 0.3 * rf(rng));
    }
    // leader
    let top = axis_at(lean, h, h);
    for k in 0..2 {
        let a = k as f32 * std::f32::consts::FRAC_PI_2;
        let side = [a.cos(), 0.0, a.sin()];
        foliage(
            &mut m,
            add(top, [0.0, -0.4, 0.0]),
            [0.0, 1.4, 0.0],
            mul(side, 0.7),
            spray,
            1.05,
            1.0,
            crown,
        );
    }
    m
}

fn build_pine(rng: &mut SmallRng, h: f32, detail: Detail) -> MeshOut {
    let mut m = MeshOut::default();
    let full = detail == Detail::Full;
    let lean = [sn(rng) * 0.03, 0.0, sn(rng) * 0.03];
    let r0 = 0.016 * h + 0.06;
    trunk(
        &mut m,
        rng,
        h,
        r0,
        if full { 9 } else { 5 },
        lean,
        |t| {
            let k = ((t - 0.35) / 0.25).clamp(0.0, 1.0);
            [0.52 + 0.43 * k, 0.44 + 0.08 * k, 0.40 - 0.08 * k]
        },
        false,
    );
    let crown_base = h * (0.55 + 0.1 * rf(rng));
    let crown = [0.0, h * 0.83, 0.0];
    let tuft = tile_rect(tile::PINE_TUFT);
    let nb = if full { 13 } else { 8 };
    let clump = |m: &mut MeshOut, rng: &mut SmallRng, c: V3, r: f32, ao: f32| {
        let n = if full { 11 } else { 4 };
        let size = if full { 1.0 } else { 1.7 };
        for _ in 0..n {
            let up = norm([sn(rng), 0.6 + rf(rng), sn(rng)]);
            let side = norm(cross(up, norm([sn(rng), 0.0, sn(rng) + 0.01])));
            let p = add(c, mul([sn(rng), sn(rng) * 0.5, sn(rng)], r * 0.55));
            let s = r * 1.25 * size;
            foliage(
                m,
                add(p, mul(up, s * 0.25)),
                mul(side, s),
                mul(up, -s),
                tuft,
                0.92 + 0.2 * rf(rng),
                ao,
                crown,
            );
        }
    };
    for b in 0..nb {
        let t = b as f32 / nb as f32;
        let y = crown_base + (h * 0.97 - crown_base) * t;
        let yaw = b as f32 * 2.39996 + sn(rng) * 0.4;
        let elev = 0.25 + 0.5 * t + 0.2 * rf(rng);
        let len = (0.2 * h * (1.0 - 0.6 * t) + 1.0) * (0.8 + 0.4 * rf(rng));
        let dir = norm([yaw.cos() * elev.cos(), elev.sin(), yaw.sin() * elev.cos()]);
        let p0 = axis_at(lean, h, y);
        let p1 = add(p0, add(mul(dir, len * 0.55), [0.0, -0.1 * len, 0.0]));
        let p2 = add(p0, add(mul(dir, len), [0.0, 0.05 * len, 0.0]));
        branch(
            &mut m,
            &[p0, p1, p2],
            0.06 + 0.02 * len,
            [0.80, 0.50, 0.34],
            if full { 4 } else { 3 },
            false,
        );
        let ao = 0.55 + 0.45 * t;
        let cr = 1.0 + 0.4 * rf(rng);
        clump(&mut m, rng, add(p2, [0.0, 0.35, 0.0]), cr, ao);
        if full || b % 2 == 0 {
            let cr = 0.8 + 0.3 * rf(rng);
            clump(&mut m, rng, add(p1, [0.0, 0.4, 0.0]), cr, ao * 0.8);
        }
    }
    clump(
        &mut m,
        rng,
        add(axis_at(lean, h, h), [0.0, 0.2, 0.0]),
        1.1,
        1.0,
    );
    m
}

fn build_birch(rng: &mut SmallRng, h: f32, detail: Detail) -> MeshOut {
    let mut m = MeshOut::default();
    let full = detail == Detail::Full;
    let lean = [sn(rng) * 0.04, 0.0, sn(rng) * 0.04];
    let r0 = 0.013 * h + 0.05;
    trunk(
        &mut m,
        rng,
        h,
        r0,
        if full { 9 } else { 5 },
        lean,
        |t| {
            let k = (t * h / 1.6).clamp(0.0, 1.0);
            [0.45 + 0.5 * k, 0.42 + 0.5 * k, 0.40 + 0.48 * k]
        },
        true,
    );
    let crown_base = h * (0.28 + 0.1 * rf(rng));
    let crown = [0.0, crown_base + (h - crown_base) * 0.55, 0.0];
    let leaves = tile_rect(tile::BIRCH_LEAVES);
    let nb = if full { 15 } else { 8 };
    for b in 0..nb {
        let t = b as f32 / nb as f32;
        let y = crown_base + (h * 0.95 - crown_base) * t;
        let yaw = b as f32 * 2.39996 + sn(rng) * 0.4;
        let elev = 0.7 + 0.35 * rf(rng);
        let prof = (std::f32::consts::PI * (0.15 + 0.85 * t)).sin().max(0.25);
        let len = (0.3 * h * prof + 0.6) * (0.8 + 0.35 * rf(rng));
        let dir = norm([yaw.cos() * elev.cos(), elev.sin(), yaw.sin() * elev.cos()]);
        let p0 = axis_at(lean, h, y);
        let p1 = add(p0, mul(dir, len * 0.5));
        let dir2 = norm(add(dir, [0.0, -0.35, 0.0]));
        let p2 = add(p1, mul(dir2, len * 0.5));
        branch(
            &mut m,
            &[p0, p1, p2],
            0.05 + 0.012 * len,
            [0.80, 0.78, 0.74],
            if full { 4 } else { 3 },
            true,
        );
        let clumps = if full { 4 } else { 2 };
        for c in 0..clumps {
            let f = 0.35 + 0.65 * (c as f32 + rf(rng) * 0.5) / clumps as f32;
            let p = if f < 0.5 {
                lerp3(p0, p1, f / 0.5)
            } else {
                lerp3(p1, p2, (f - 0.5) / 0.5)
            };
            let n = if full { 6 } else { 3 };
            let size = if full { 1.25 } else { 2.0 };
            for _ in 0..n {
                let off = mul([sn(rng), sn(rng) * 0.6, sn(rng)], 0.7);
                let hang = norm([sn(rng) * 0.5, -1.0, sn(rng) * 0.5]);
                let side = norm(cross(hang, norm([sn(rng), 0.0, sn(rng) + 0.01])));
                let cc = add(add(p, off), mul(hang, size * 0.3));
                let ao = (0.35 + 0.65 * f) * (0.6 + 0.4 * t);
                foliage(
                    &mut m,
                    cc,
                    mul(side, size),
                    mul(hang, size * 1.1),
                    leaves,
                    0.9 + 0.25 * rf(rng),
                    ao,
                    crown,
                );
            }
        }
    }
    m
}

pub fn build_tree(species: Species, variant: usize, detail: Detail) -> TreeModel {
    let seed = 0x5EED_0000u64 + species as u64 * 97 + variant as u64 * 13;
    let mut rng = SmallRng::seed_from_u64(seed);
    let hmul = [1.0, 0.86, 1.13][variant % 3];
    let mesh = match species {
        Species::Spruce => build_spruce(&mut rng, 21.0 * hmul, detail),
        Species::Pine => build_pine(&mut rng, 23.0 * hmul, detail),
        Species::Birch => build_birch(&mut rng, 17.0 * hmul, detail),
    };
    let mut half_w = 0.5f32;
    let mut height = 1.0f32;
    for p in &mesh.positions {
        half_w = half_w.max(p[0].abs()).max(p[2].abs());
        height = height.max(p[1]);
    }
    // uv2.y = height fraction, used by the shader's canopy light
    let mut mesh = mesh;
    for (uv2, p) in mesh.uv2.iter_mut().zip(&mesh.positions) {
        uv2[1] = (p[1] / height).clamp(0.0, 1.0);
    }
    TreeModel {
        mesh,
        half_w,
        height,
    }
}
