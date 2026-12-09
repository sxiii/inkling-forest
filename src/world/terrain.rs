//! Terrain: static mesh with per-vertex position / normal / color.
//! Ported from v1 (same banding rules, same grid); the mesh is plain data and
//! is lifted into a Bevy mesh by the render layer.

use super::field::{Field, HF_SEGS, HF_SPACING};
use super::forest::stand_density;
use super::heightmap::{
    WORLD_SIZE, fbm, snow_biome_mask, steppe_biome_mask, terrain_height, terrain_slope,
    volcano_biome_mask,
};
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
        let alpine = [snow[0] * m, snow[1] * m, snow[2] * m];
        let regional_snow = snow_biome_mask(x, z);
        return [
            grass[0] * (1.0 - regional_snow) + alpine[0] * regional_snow,
            grass[1] * (1.0 - regional_snow) + alpine[1] * regional_snow,
            grass[2] * (1.0 - regional_snow) + alpine[2] * regional_snow,
        ];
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
    // Keep distinct geology in the additional biome regions.
    let snow_mask = snow_biome_mask(x, z);
    let steppe_mask = steppe_biome_mask(x, z);
    let volcano_mask = volcano_biome_mask(x, z);
    let dry = [
        0.34 + broad * 0.14,
        0.25 + broad * 0.11,
        0.11 + broad * 0.055,
    ];
    let ash_noise = fbm(x * 0.018, z * 0.018, 531, 3);
    let ash = [
        0.075 + ash_noise * 0.11,
        0.061 + ash_noise * 0.09,
        0.055 + ash_noise * 0.075,
    ];
    let snowy = [
        0.74 + broad * 0.10,
        0.81 + broad * 0.09,
        0.87 + broad * 0.08,
    ];
    let mut color = grass;
    for (biome, target) in [(snow_mask, snowy), (steppe_mask, dry), (volcano_mask, ash)] {
        for channel in 0..3 {
            color[channel] = color[channel] * (1.0 - biome) + target[channel] * biome;
        }
    }
    color
}

/// Terrain on the shared height grid. Vertex colour alpha carries the stand
/// density so the shader can paint forest floor under the trees.
pub fn build_terrain(field: &Field) -> MeshOut {
    const EXTEND_SEGS: usize = 256;
    let seg = HF_SEGS + EXTEND_SEGS * 2;
    let n = seg + 1;
    let field_n = HF_SEGS + 1;
    let mut m = MeshOut::default();
    for j in 0..n {
        for i in 0..n {
            let fi = i as isize - EXTEND_SEGS as isize;
            let fj = j as isize - EXTEND_SEGS as isize;
            let x = fi as f32 * HF_SPACING;
            let z = fj as f32 * HF_SPACING;
            let inside_field =
                (0..=HF_SEGS as isize).contains(&fi) && (0..=HF_SEGS as isize).contains(&fj);
            let h = if inside_field {
                field.heights[fj as usize * field_n + fi as usize]
            } else {
                terrain_height(x, z)
            };
            let normal = if inside_field {
                field.normal(x, z)
            } else {
                let d = HF_SPACING;
                let hx = (terrain_height(x + d, z) - terrain_height(x - d, z)) / (2.0 * d);
                let hz = (terrain_height(x, z + d) - terrain_height(x, z - d)) / (2.0 * d);
                let inv_len = (hx * hx + 1.0 + hz * hz).sqrt().recip();
                [-hx * inv_len, inv_len, -hz * inv_len]
            };
            let slope = terrain_slope(x, z);
            let c = terrain_color(x, z, h, slope);
            let d = if (0.0..=WORLD_SIZE).contains(&x) && (0.0..=WORLD_SIZE).contains(&z) {
                stand_density(field, x, z)
            } else {
                0.0
            };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_mesh_extends_beyond_the_playable_world() {
        let field = Field::build();
        let terrain = build_terrain(&field);
        let min_x = terrain
            .positions
            .iter()
            .map(|p| p[0])
            .fold(f32::INFINITY, f32::min);
        let max_x = terrain
            .positions
            .iter()
            .map(|p| p[0])
            .fold(f32::NEG_INFINITY, f32::max);
        let min_z = terrain
            .positions
            .iter()
            .map(|p| p[2])
            .fold(f32::INFINITY, f32::min);
        let max_z = terrain
            .positions
            .iter()
            .map(|p| p[2])
            .fold(f32::NEG_INFINITY, f32::max);

        assert!(min_x < 0.0 && min_z < 0.0);
        assert!(max_x > WORLD_SIZE && max_z > WORLD_SIZE);
    }
}
