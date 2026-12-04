//! Terrain: static mesh with per-vertex position / normal / color.
//! Ported from v1 (same banding rules, same grid); the mesh is plain data and
//! is lifted into a Bevy mesh by the render layer.

use super::field::{Field, HF_SEGS, HF_SPACING};
use super::forest::stand_density;
use super::heightmap::{fbm, terrain_slope};
use super::mesh::{MeshOut, kind};

#[inline]
fn terrain_color(x: f32, z: f32, h: f32, slope: f32) -> [f32; 3] {
    // Broad-scale variation only: fine mottling happens in the fragment shader
    // (screen-stable), not baked into per-vertex colors at 16m spacing where it
    // would alias into stripes.
    let n = fbm(x * 0.008 + 77.0, z * 0.008 - 13.0, 99, 3); // [0,1] variation
    let g = 0.42 + 0.34 * n; // grass variation
    let broad = fbm(x * 0.021 - 5.0, z * 0.021 + 21.0, 17, 2); // ~45m broad tone
    let grass_mod = 0.82 + 0.36 * (broad - 0.5);
    let grass = [
        (0.22 * g + 0.07) * grass_mod,
        (0.38 * g + 0.11) * grass_mod,
        (0.17 * g + 0.04) * grass_mod,
    ];
    let dirt = [0.44, 0.33, 0.22];
    let rock = [0.44, 0.40, 0.38];
    let snow = [0.88, 0.90, 0.94];

    // Slope vs height
    if h > 165.0 && slope < 1.05 {
        // mountain snow
        let m = 0.9 + 0.2 * broad;
        return [snow[0] * m, snow[1] * m, snow[2] * m];
    } else if slope > 0.62 || (h > 120.0 && slope > 0.42) {
        // rock (and snow patches up high)
        let t = (h - 120.0).clamp(0.0, 1.0) * 0.5;
        return [
            (rock[0] * (1.0 - t) + snow[0] * t) * grass_mod,
            (rock[1] * (1.0 - t) + snow[1] * t) * grass_mod,
            (rock[2] * (1.0 - t) + snow[2] * t) * grass_mod,
        ];
    } else if slope > 0.34 {
        // dirt track / scree
        return [
            dirt[0] * grass_mod,
            dirt[1] * grass_mod,
            dirt[2] * grass_mod,
        ];
    }
    // grass
    grass
}

/// Terrain on the shared height grid. Vertex colour alpha carries the stand
/// density so the shader can paint forest floor under the trees.
pub fn build_terrain(field: &Field) -> MeshOut {
    let seg = HF_SEGS;
    let n = seg + 1;
    let mut m = MeshOut::default();
    for j in 0..n {
        for i in 0..n {
            let x = i as f32 * HF_SPACING;
            let z = j as f32 * HF_SPACING;
            let h = field.heights[j * n + i];
            let normal = field.normal(x, z);
            let slope = terrain_slope(x, z);
            let c = terrain_color(x, z, h, slope);
            let d = stand_density(field, x, z);
            m.vertex(
                [x, h, z],
                normal,
                [c[0], c[1], c[2], d],
                [x / 8.0, z / 8.0],
                [kind::TERRAIN, 0.0],
            );
        }
    }
    for j in 0..seg {
        for i in 0..seg {
            let a = (j * n + i) as u32;
            let b = a + 1;
            let c = ((j + 1) * n + i) as u32;
            let d = c + 1;
            m.tri(a, c, b);
            m.tri(b, c, d);
        }
    }
    m
}
