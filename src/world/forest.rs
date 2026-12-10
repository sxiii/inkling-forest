//! Forest: dense seeded placement, cell partition, far proxy cards and
//! streamed ground cover (grass, ferns, bilberry, litter, rocks, logs, stumps).

use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};

use super::atlas::{tile, tile_rect};
use super::field::Field;
use super::heightmap::{VOLCANO_CENTER, WORLD_SIZE, fbm, value_noise};
use super::mesh::{MeshOut, V3, add, cross, kind, mul, norm};
use super::trees::{Species, VARIANTS};

#[derive(Clone, Copy, Debug)]
pub struct TreeInstance {
    pub x: f32,
    pub base_y: f32,
    pub z: f32,
    pub scale: f32,
    pub yaw: f32,
    pub species: Species,
    pub variant: usize,
    pub tint: f32,
}

pub const CELL_SIZE: f32 = 64.0;
pub const GRID_CELLS: usize = (WORLD_SIZE / CELL_SIZE) as usize;
/// Mean spacing of the placement lattice in dense stands (metres).
pub const TREE_SPACING: f32 = 4.2;

pub fn cell_id(x: f32, z: f32) -> usize {
    let i = ((x / CELL_SIZE).floor().max(0.0) as usize).min(GRID_CELLS - 1);
    let j = ((z / CELL_SIZE).floor().max(0.0) as usize).min(GRID_CELLS - 1);
    j * GRID_CELLS + i
}

pub fn cell_center(cell: usize) -> (f32, f32) {
    (
        ((cell % GRID_CELLS) as f32 + 0.5) * CELL_SIZE,
        ((cell / GRID_CELLS) as f32 + 0.5) * CELL_SIZE,
    )
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Stand density in [0,1]: the macro forest mask plus small clearings.
pub fn stand_density(field: &Field, x: f32, z: f32) -> f32 {
    let d = field.density(x, z);
    let clearing = smoothstep(0.30, 0.42, fbm(x * 0.011 + 5.0, z * 0.011 - 9.0, 313, 3));
    (smoothstep(0.02, 0.45, d) * (0.25 + 0.75 * clearing)).clamp(0.0, 1.0)
}

pub fn place_trees(field: &Field) -> Vec<TreeInstance> {
    let n = (WORLD_SIZE / TREE_SPACING) as usize;
    let mut trees = Vec::with_capacity(200_000);
    for j in 0..n {
        let mut rng = SmallRng::seed_from_u64(0x7EE5_0000 + j as u64);
        for i in 0..n {
            let x = (i as f32 + 0.5 + (rng.random::<f32>() - 0.5) * 0.9) * TREE_SPACING;
            let z = (j as f32 + 0.5 + (rng.random::<f32>() - 0.5) * 0.9) * TREE_SPACING;
            let keep = rng.random::<f32>();
            let r_scale = rng.random::<f32>();
            let r_scale2 = rng.random::<f32>();
            let r_sp = rng.random::<f32>();
            let r_var = rng.random::<f32>();
            let r_tint = rng.random::<f32>();
            let r_yaw = rng.random::<f32>();
            let d = stand_density(field, x, z);
            if d < 0.02 || keep > d.powf(1.2) {
                continue;
            }
            let volcano_distance = (x - VOLCANO_CENTER.0).hypot(z - VOLCANO_CENTER.1);
            let max_slope = if volcano_distance < 790.0 { 0.92 } else { 0.55 };
            if field.slope(x, z) > max_slope {
                continue;
            }
            let h = field.height(x, z);
            // species: pine on higher / drier ground, birch on edges and in patches
            let dry = fbm(x * 0.0035 + 21.0, z * 0.0035 - 4.0, 71, 3) + (h - 20.0) * 0.006;
            let birch_patch = fbm(x * 0.006 - 3.0, z * 0.006 + 17.0, 191, 3);
            let w_birch =
                (0.03 + 0.35 * (1.0 - d) + smoothstep(0.58, 0.72, birch_patch) * 0.55).min(0.7);
            let w_pine = smoothstep(0.5, 0.66, dry) * 0.8;
            let species = if r_sp < w_birch * 0.6 {
                Species::Birch
            } else if r_sp < w_birch * 0.6 + w_pine * (1.0 - w_birch * 0.6) {
                Species::Pine
            } else {
                Species::Spruce
            };
            // stand structure: canopy trees + an understorey of young trees
            let scale = if r_scale < 0.28 {
                0.22 + 0.38 * r_scale2
            } else {
                0.68 + 0.5 * r_scale2 * r_scale2 + 0.12 * value_noise(x * 0.02, z * 0.02, 5)
            };
            trees.push(TreeInstance {
                x,
                base_y: h,
                z,
                scale,
                yaw: r_yaw * std::f32::consts::TAU,
                species,
                variant: ((r_var * VARIANTS as f32) as usize).min(VARIANTS - 1),
                tint: 0.84 + 0.32 * r_tint,
            });
        }
    }
    trees
}

pub fn partition_cells(trees: &[TreeInstance]) -> Vec<Vec<TreeInstance>> {
    let mut cells = vec![Vec::new(); GRID_CELLS * GRID_CELLS];
    for t in trees {
        cells[cell_id(t.x, t.z)].push(*t);
    }
    cells
}

/// Far LOD: per tree two crossed impostor cards + one top-down card, merged per cell.
/// `dims[species][variant] = (half_w, height)` of the source models.
pub fn build_proxy_cell(trees: &[TreeInstance], dims: &[[(f32, f32); VARIANTS]; 3]) -> MeshOut {
    let mut m = MeshOut::default();
    for t in trees {
        let s = t.species as usize;
        let (hw, ht) = dims[s][t.variant];
        let hw = hw * t.scale * 0.92;
        let ht = ht * t.scale;
        let side_rect = tile_rect(tile::IMPOSTOR_SIDE + s);
        let top_rect = tile_rect(tile::IMPOSTOR_TOP + s);
        let col = [t.tint, t.tint, t.tint, 1.0];
        let base = [t.x, t.base_y - 0.3, t.z];
        for k in 0..2 {
            let a = t.yaw + k as f32 * std::f32::consts::FRAC_PI_2;
            let u = [a.cos(), 0.0, a.sin()];
            let cn = [-u[2], 0.0, u[0]];
            let center = add(base, [0.0, ht * 0.5, 0.0]);
            let nl = norm(add(add(mul(u, -0.55), [0.0, 0.55, 0.0]), mul(cn, 0.3)));
            let nr = norm(add(add(mul(u, 0.55), [0.0, 0.55, 0.0]), mul(cn, 0.3)));
            m.card(
                center,
                mul(u, 2.0 * hw),
                [0.0, -ht, 0.0],
                side_rect,
                col,
                kind::PROXY,
                0.0,
                [nl, nr, nr, nl],
            );
        }
        let top_y = match t.species {
            Species::Spruce => 0.42,
            Species::Pine => 0.84,
            Species::Birch => 0.62,
        };
        let (sa, ca) = t.yaw.sin_cos();
        let up = [0.0, 1.0, 0.0];
        m.card(
            add(base, [0.0, ht * top_y, 0.0]),
            [ca * 2.0 * hw, 0.0, sa * 2.0 * hw],
            [-sa * 2.0 * hw, 0.0, ca * 2.0 * hw],
            top_rect,
            col,
            kind::PROXY,
            1.0,
            [up; 4],
        );
    }
    m
}

#[allow(clippy::too_many_arguments)]
fn crossed(
    m: &mut MeshOut,
    base: V3,
    yaw: f32,
    w: f32,
    h: f32,
    n: usize,
    rect: [f32; 4],
    col: [f32; 4],
    ground_n: V3,
) {
    for k in 0..n {
        let a = yaw + k as f32 * std::f32::consts::PI / n as f32;
        let u = [a.cos() * w, 0.0, a.sin() * w];
        let nrm = norm(add(mul(ground_n, 0.8), mul(norm([-u[2], 0.0, u[0]]), 0.2)));
        m.card(
            add(base, [0.0, h * 0.5 - 0.04, 0.0]),
            u,
            [0.0, -h, 0.0],
            rect,
            col,
            kind::GROUND_CARD,
            0.0,
            [nrm; 4],
        );
    }
}

fn rock(m: &mut MeshOut, rng: &mut SmallRng, c: V3, r: f32, variant: u32) {
    // variant 0: boulder  1: flat slab  2: mossy boulder  3: dark shale
    let (rings, segs, squash, tint, widen) = match variant {
        1 => (
            4usize,
            6usize,
            0.20 + 0.12 * rng.random::<f32>(),
            [0.52, 0.49, 0.44],
            1.35f32,
        ),
        2 => (
            5usize,
            8usize,
            0.45 + 0.28 * rng.random::<f32>(),
            [0.40, 0.50, 0.33],
            1.00f32,
        ),
        3 => (
            5usize,
            8usize,
            0.45 + 0.28 * rng.random::<f32>(),
            [0.33, 0.33, 0.37],
            1.00f32,
        ),
        _ => (
            5usize,
            8usize,
            0.45 + 0.30 * rng.random::<f32>(),
            [0.46, 0.45, 0.43],
            1.00f32,
        ),
    };
    let base = m.positions.len() as u32;
    let seed = (rng.random::<f32>() * 1000.0) as u32;
    for i in 0..=rings {
        let th = i as f32 / rings as f32 * std::f32::consts::PI;
        for k in 0..=segs {
            let ph = k as f32 / segs as f32 * std::f32::consts::TAU;
            let d = [th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()];
            let bump = 0.75
                + 0.5 * value_noise(d[0] * 2.3 + d[1] * 1.7 + 7.0, d[2] * 2.3 - d[1] * 1.1, seed);
            let p = [
                c[0] + d[0] * r * bump * widen,
                c[1] + d[1] * r * squash * bump,
                c[2] + d[2] * r * bump * widen,
            ];
            let shade = 0.85 + 0.3 * rng.random::<f32>();
            m.vertex(
                p,
                d,
                [
                    tint[0] * shade,
                    tint[1] * shade,
                    tint[2] * shade,
                    0.55 + 0.45 * (d[1] * 0.5 + 0.5),
                ],
                [k as f32 / segs as f32, i as f32 / rings as f32],
                [kind::ROCK, 0.0],
            );
        }
    }
    let row = (segs + 1) as u32;
    for i in 0..rings as u32 {
        for k in 0..segs as u32 {
            let a = base + i * row + k;
            m.tri(a, a + 1, a + row);
            m.tri(a + 1, a + row + 1, a + row);
        }
    }
}

/// Near ground cover for one cell, in world space.
pub fn build_groundcover_cell(field: &Field, cell: usize, trees: &[TreeInstance]) -> MeshOut {
    let mut m = MeshOut::default();
    let mut rng = SmallRng::seed_from_u64(0x6C0FE + cell as u64 * 7919);
    let x0 = (cell % GRID_CELLS) as f32 * CELL_SIZE;
    let z0 = (cell / GRID_CELLS) as f32 * CELL_SIZE;
    let cx = x0 + CELL_SIZE * 0.5;
    let cz = z0 + CELL_SIZE * 0.5;
    if field.height(cx, cz) > 150.0 {
        return m;
    }
    let canopy = stand_density(field, cx, cz);
    let place = |rng: &mut SmallRng| -> Option<(V3, V3, f32)> {
        let x = x0 + rng.random::<f32>() * CELL_SIZE;
        let z = z0 + rng.random::<f32>() * CELL_SIZE;
        if field.slope(x, z) > 0.7 {
            return None;
        }
        Some((
            [x, field.height(x, z), z],
            field.normal(x, z),
            stand_density(field, x, z),
        ))
    };
    let grass = tile_rect(tile::GRASS);
    let fern = tile_rect(tile::FERN);
    let bil = tile_rect(tile::BILBERRY);
    let litter = tile_rect(tile::LITTER);

    let n_grass = (1100.0 * (0.25 + 0.75 * (1.0 - canopy))) as usize;
    for _ in 0..n_grass {
        if let Some((p, n, d)) = place(&mut rng) {
            if rng.random::<f32>() < d * 0.6 {
                continue;
            }
            let s = 0.6 + 0.6 * rng.random::<f32>();
            let tint = 0.85 + 0.3 * rng.random::<f32>();
            let yaw = rng.random::<f32>() * std::f32::consts::TAU;
            // Three distinguishable grass types, not just one shape:
            //   0.0-0.55  meadow tuft (dense, 3 blades)
            //   0.55-0.80 tall reed  (thin, high, 2 blades, grey-green)
            //   0.80-1.00 spiky tussock (wide, short, 4 blades, warm yellow-green)
            let pick = rng.random::<f32>();
            if pick < 0.55 {
                crossed(
                    &mut m,
                    p,
                    yaw,
                    0.9 * s,
                    0.75 * s,
                    3,
                    grass,
                    [tint, tint, tint * 0.9, 0.75],
                    n,
                );
            } else if pick < 0.80 {
                crossed(
                    &mut m,
                    p,
                    yaw,
                    0.42 * s,
                    1.45 * s,
                    2,
                    grass,
                    [tint * 0.92, tint * 1.06, tint * 0.74, 0.78],
                    n,
                );
            } else {
                crossed(
                    &mut m,
                    p,
                    yaw,
                    1.18 * s,
                    0.52 * s,
                    4,
                    grass,
                    [tint * 1.12, tint * 1.10, tint * 0.62, 0.75],
                    n,
                );
            }
        }
    }
    let n_fern = (380.0 * canopy) as usize;
    for _ in 0..n_fern {
        if let Some((p, n, d)) = place(&mut rng) {
            if rng.random::<f32>() > d + 0.1 {
                continue;
            }
            let s = 0.7 + 0.7 * rng.random::<f32>();
            let fronds = 5 + (rng.random::<f32>() * 3.0) as usize;
            let tint = 0.85 + 0.3 * rng.random::<f32>();
            for k in 0..fronds {
                let a =
                    k as f32 / fronds as f32 * std::f32::consts::TAU + rng.random::<f32>() * 0.5;
                let elev = 0.55 + 0.35 * rng.random::<f32>();
                let dir = [a.cos() * elev.cos(), elev.sin(), a.sin() * elev.cos()];
                let len = 1.0 * s;
                let side = norm(cross(dir, [0.0, 1.0, 0.0]));
                let nrm = norm(add(mul(n, 0.7), mul(dir, 0.3)));
                m.card(
                    add(p, mul(dir, len * 0.5)),
                    mul(side, len * 0.55),
                    mul(dir, -len),
                    fern,
                    [tint, tint, tint * 0.9, 0.8],
                    kind::GROUND_CARD,
                    0.0,
                    [nrm; 4],
                );
            }
        }
    }
    let n_bil = (1700.0 * canopy) as usize;
    for _ in 0..n_bil {
        if let Some((p, n, d)) = place(&mut rng) {
            if rng.random::<f32>() > d {
                continue;
            }
            let s = 0.6 + 0.5 * rng.random::<f32>();
            let tint = 0.85 + 0.3 * rng.random::<f32>();
            crossed(
                &mut m,
                p,
                rng.random::<f32>() * std::f32::consts::TAU,
                0.8 * s,
                0.45 * s,
                2,
                bil,
                [tint, tint, tint, 0.7],
                n,
            );
        }
    }
    let n_litter = (170.0 * canopy) as usize;
    for _ in 0..n_litter {
        if let Some((p, n, _)) = place(&mut rng) {
            let s = 1.4 + 1.4 * rng.random::<f32>();
            let a = rng.random::<f32>() * std::f32::consts::TAU;
            let t1 = norm(cross(n, [a.cos(), 0.0, a.sin()]));
            let t2 = cross(t1, n);
            let tint = 0.8 + 0.3 * rng.random::<f32>();
            m.card(
                add(p, mul(n, 0.04)),
                mul(t1, s),
                mul(t2, s),
                litter,
                [tint, tint, tint, 0.85],
                kind::GROUND_CARD,
                0.0,
                [n; 4],
            );
        }
    }
    for _ in 0..(3.0 + 6.0 * rng.random::<f32>()) as usize {
        if let Some((p, _, _)) = place(&mut rng) {
            let r = 0.25 + 1.1 * rng.random::<f32>().powi(2);
            let variant = (rng.random::<f32>() * 4.0) as u32;
            let base = add(p, [0.0, -r * 0.15, 0.0]);
            if variant == 3 {
                // boulder pile: a big boulder with a smaller one beside it
                rock(&mut m, &mut rng, base, r, 0);
                rock(
                    &mut m,
                    &mut rng,
                    [base[0] + r * 0.45, base[1] + r * 0.55, base[2] + r * 0.35],
                    r * 0.55,
                    2,
                );
            } else {
                rock(&mut m, &mut rng, base, r, variant);
            }
        }
    }
    // fallen logs and stumps in stands
    let n_logs = (canopy * 4.0 * rng.random::<f32>()) as usize;
    for _ in 0..n_logs {
        if let Some((p, _, _)) = place(&mut rng) {
            let a = rng.random::<f32>() * std::f32::consts::TAU;
            let len = 4.0 + 6.0 * rng.random::<f32>();
            let r = 0.12 + 0.18 * rng.random::<f32>();
            let q = [p[0] + a.cos() * len, 0.0, p[2] + a.sin() * len];
            let q = [q[0], field.height(q[0], q[2]), q[2]];
            let path: Vec<V3> = (0..=4)
                .map(|i| {
                    let f = i as f32 / 4.0;
                    let x = p[0] + (q[0] - p[0]) * f;
                    let z = p[2] + (q[2] - p[2]) * f;
                    [x, field.height(x, z) + r * 0.75, z]
                })
                .collect();
            let radii: Vec<f32> = (0..=4).map(|i| r * (1.0 - 0.35 * i as f32 / 4.0)).collect();
            m.tube(
                &path,
                &radii,
                7,
                |_, _| [0.50, 0.44, 0.38, 0.7],
                kind::BARK,
                1.0,
                true,
            );
        }
    }
    for t in trees.iter().take((canopy * 3.0) as usize) {
        let x = t.x + 1.8;
        let z = t.z - 1.3;
        let r = 0.18 + 0.2 * (t.tint - 0.84) * 3.0;
        let h = field.height(x, z);
        let path = [[x, h - 0.2, z], [x, h + 0.25, z], [x, h + 0.45, z]];
        m.tube(
            &path,
            &[r * 1.3, r, r * 0.95],
            8,
            |_, _| [0.52, 0.44, 0.38, 0.75],
            kind::BARK,
            1.0,
            true,
        );
    }
    m
}

/// Find a pleasant spawn point inside a dense stand near (x, z).
pub fn find_forest_spawn(field: &Field, x: f32, z: f32) -> (f32, f32) {
    let mut best = (x, z);
    let mut best_d = -1.0;
    for r in 0..40 {
        for k in 0..16 {
            let a = k as f32 / 16.0 * std::f32::consts::TAU;
            let px = x + a.cos() * r as f32 * 40.0;
            let pz = z + a.sin() * r as f32 * 40.0;
            let d = stand_density(field, px, pz);
            if d > best_d && field.slope(px, pz) < 0.25 {
                best_d = d;
                best = (px, pz);
            }
        }
        if best_d > 0.85 {
            break;
        }
    }
    best
}
