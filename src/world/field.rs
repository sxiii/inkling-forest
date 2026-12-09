//! Cached height / density grids so placement and the terrain mesh agree
//! exactly (trees sit on the rendered surface, not the analytic one).

use super::heightmap::{WORLD_SIZE, forest_density, terrain_height};

pub const HF_SEGS: usize = 512;
pub const HF_SPACING: f32 = WORLD_SIZE / HF_SEGS as f32;
const DENSITY_SEGS: usize = 256;

pub struct Field {
    pub heights: Vec<f32>,
    density: Vec<f32>,
}

impl Field {
    pub fn build() -> Field {
        let n = HF_SEGS + 1;
        let mut heights = vec![0.0; n * n];
        for j in 0..n {
            for i in 0..n {
                heights[j * n + i] = terrain_height(i as f32 * HF_SPACING, j as f32 * HF_SPACING);
            }
        }
        let dn = DENSITY_SEGS + 1;
        let ds = WORLD_SIZE / DENSITY_SEGS as f32;
        let mut density = vec![0.0; dn * dn];
        for j in 0..dn {
            for i in 0..dn {
                density[j * dn + i] = forest_density(i as f32 * ds, j as f32 * ds);
            }
        }

        Field { heights, density }
    }

    fn bilerp(grid: &[f32], segs: usize, spacing: f32, x: f32, z: f32) -> f32 {
        let n = segs + 1;
        let fx = (x / spacing).clamp(0.0, segs as f32 - 1e-3);
        let fz = (z / spacing).clamp(0.0, segs as f32 - 1e-3);
        let i = fx as usize;
        let j = fz as usize;
        let tx = fx - i as f32;
        let tz = fz - j as f32;
        let a = grid[j * n + i];
        let b = grid[j * n + i + 1];
        let c = grid[(j + 1) * n + i];
        let d = grid[(j + 1) * n + i + 1];
        (a + (b - a) * tx) * (1.0 - tz) + (c + (d - c) * tx) * tz
    }

    /// Height of the rendered terrain surface, interpolated across the same
    /// diagonal split used by the terrain mesh.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let fx = (x / HF_SPACING).clamp(0.0, HF_SEGS as f32 - 1e-3);
        let fz = (z / HF_SPACING).clamp(0.0, HF_SEGS as f32 - 1e-3);
        let i = fx as usize;
        let j = fz as usize;
        let tx = fx - i as f32;
        let tz = fz - j as f32;
        let n = HF_SEGS + 1;
        let a = self.heights[j * n + i];
        let b = self.heights[j * n + i + 1];
        let c = self.heights[(j + 1) * n + i];
        let d = self.heights[(j + 1) * n + i + 1];

        if tx + tz <= 1.0 {
            a * (1.0 - tx - tz) + b * tx + c * tz
        } else {
            b * (1.0 - tz) + c * (1.0 - tx) + d * (tx + tz - 1.0)
        }
    }

    pub fn density(&self, x: f32, z: f32) -> f32 {
        Self::bilerp(
            &self.density,
            DENSITY_SEGS,
            WORLD_SIZE / DENSITY_SEGS as f32,
            x,
            z,
        )
    }

    pub fn slope(&self, x: f32, z: f32) -> f32 {
        let d = HF_SPACING;
        let hx = self.height(x + d, z) - self.height(x - d, z);
        let hz = self.height(x, z + d) - self.height(x, z - d);
        (hx * hx + hz * hz).sqrt() / (2.0 * d)
    }

    pub fn normal(&self, x: f32, z: f32) -> [f32; 3] {
        let d = HF_SPACING;
        let hx = (self.height(x + d, z) - self.height(x - d, z)) / (2.0 * d);
        let hz = (self.height(x, z + d) - self.height(x, z - d)) / (2.0 * d);
        let l = (hx * hx + 1.0 + hz * hz).sqrt();
        [-hx / l, 1.0 / l, -hz / l]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_height_samples_follow_the_mesh_triangle_diagonal() {
        let field = Field::build();
        let x = HF_SPACING * 10.5;
        let z = HF_SPACING * 20.25;
        let n = HF_SEGS + 1;
        let a = field.heights[20 * n + 10];
        let b = field.heights[20 * n + 11];
        let c = field.heights[21 * n + 10];
        let expected = a * 0.25 + b * 0.5 + c * 0.25;
        assert!((field.height(x, z) - expected).abs() < 1e-5);
    }
}
