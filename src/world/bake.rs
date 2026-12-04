//! Voxel ambient GI: per-cell irradiance grid baked at worldgen time.
//!
//! Grid: 128 x 128 texels over the 4096m world (32m per texel).
//! Each texel stores a 3-component linear irradiance (ambient light) for that
//! area, used by the scene shader as a cheap, shadowed ambient term.
//! Ported verbatim from v1.

use super::heightmap::{WORLD_SIZE, fbm, forest_density, terrain_height, terrain_slope};

pub const GI_CELLS: usize = 128;
pub const GI_SIZE: usize = GI_CELLS * GI_CELLS;

/// Bake the irradiance grid into a flat RGBA8 byte buffer (16_384 x 4 bytes).
/// Channel mapping: R = light (red), G = green, B = blue, A = 255.
pub fn bake_irradiance() -> Vec<u8> {
    let mut out = vec![0u8; GI_SIZE * 4];
    let cell = WORLD_SIZE / GI_CELLS as f32;

    for j in 0..GI_CELLS {
        for i in 0..GI_CELLS {
            let x = (i as f32 + 0.5) * cell;
            let z = (j as f32 + 0.5) * cell;
            let h = terrain_height(x, z);
            let slope = terrain_slope(x, z);
            let forest = forest_density(x, z);

            // Normal from slope
            let d = 20.0;
            let hx = terrain_height(x + d, z) - terrain_height(x - d, z);
            let hz = terrain_height(x, z + d) - terrain_height(x, z - d);
            let nx = -hx / (2.0 * d);
            let nz = -hz / (2.0 * d);
            let nl = (nx * nx + 1.0 + nz * nz).sqrt().max(1e-6);
            let ny = 1.0 / nl;
            let n = [nx / nl, ny, nz / nl];

            // Occlusion: does the cell sit in a hollow? sample a 3x3 ring at 96m radius
            let mut occ = 0.0f32;
            let mut count = 0.0;
            for dz in -1..=1i32 {
                for dx in -1..=1i32 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let ox = x + dx as f32 * 96.0;
                    let oz = z + dz as f32 * 96.0;
                    if ox < 0.0 || oz < 0.0 || ox >= WORLD_SIZE || oz >= WORLD_SIZE {
                        continue;
                    }
                    let oh = terrain_height(ox, oz);
                    let rel = oh - h; // >0 means the neighbour towers above us
                    if rel > 20.0 {
                        occ += 1.0;
                    }
                    count += 1.0;
                }
            }
            let occlusion = if count > 0.0 { occ / count } else { 0.0 };

            // Forest darkening + hollow darkening
            let forest_shade = 1.0 - forest * 0.30;
            let hollow = 1.0 - occlusion * 0.55;

            // Noise jitter for variation
            let jit = fbm(x * 0.004 + 401.0, z * 0.004 - 17.0, 77, 2);
            let jitter = 0.88 + 0.24 * jit;

            // Sky ambient: stronger on open slopes facing up, darker in hollows
            let sky = 0.50 + 0.34 * n[1].max(0.0);

            // Slopes face light slightly; steep slopes are darker/colder
            let slope_shade = 1.0 - (slope * 0.55).clamp(0.0, 0.5);

            let irradiance = (sky * forest_shade * hollow * jitter * slope_shade).clamp(0.02, 1.4);

            // Slight blue tint typical of skylight
            let r = irradiance * 0.96;
            let g = irradiance * 0.99;
            let b = irradiance * 1.12;

            let idx = (j * GI_CELLS + i) * 4;
            out[idx] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            out[idx + 1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
            out[idx + 2] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
            out[idx + 3] = 255;
        }
    }
    out
}
