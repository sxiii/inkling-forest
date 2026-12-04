//! Procedural heightmap: forest valley + high mountain backdrop at the north edge.
//! Pure functions (no rendering deps): shared by the world builder, collision,
//! placement, and the GI bake. Ported verbatim from v1.

/// World size in metres (square).
pub const WORLD_SIZE: f32 = 4096.0;

#[inline]
fn hash2(ix: i32, iz: i32, seed: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(374761393)
        ^ (iz as u32).wrapping_mul(668265263)
        ^ seed.wrapping_mul(1220703125);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h = h ^ (h >> 16);
    h as u32 as f32 / u32::MAX as f32
}

#[inline]
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// 2D value noise in [0,1]
pub fn value_noise(x: f32, z: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iz = z.floor() as i32;
    let fx = x - ix as f32;
    let fz = z - iz as f32;
    let a = hash2(ix, iz, seed);
    let b = hash2(ix + 1, iz, seed);
    let c = hash2(ix, iz + 1, seed);
    let d = hash2(ix + 1, iz + 1, seed);
    let sx = smooth(fx);
    let sz = smooth(fz);
    let ab = a + (b - a) * sx;
    let cd = c + (d - c) * sx;
    ab + (cd - ab) * sz
}

/// 2D fractal Brownian motion, n octaves, [0,1]
pub fn fbm(x: f32, z: f32, seed: u32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp * value_noise(x * freq, z * freq, seed ^ (i * 1013));
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / norm.max(1e-6)
}

/// Ridged multifractal — sharp crests, [0,1]
pub fn ridged(x: f32, z: f32, seed: u32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        let n = 1.0 - (2.0 * value_noise(x * freq, z * freq, seed ^ (i * 7919)) - 1.0).abs();
        sum += amp * n * n;
        norm += amp;
        amp *= 0.5;
        freq *= 2.17;
    }
    sum / norm.max(1e-6)
}

/// Distance to the valley line (gentle forest valley).
fn valley_dist(x: f32, z: f32) -> f32 {
    let d = ((x - 2048.0).powi(2) as f32 + (z - 2400.0).powi(2) as f32).sqrt();
    d
}

fn mountain_envelope(z: f32) -> f32 {
    // full strength near the north edge (z ~ 0), fade out by z ~ 2600
    let t = (z - 350.0) / (2600.0 - 350.0);
    1.0 - t.clamp(0.0, 1.0)
}

/// World-space terrain height. Pure function; also used for placement/collision.
pub fn terrain_height(x: f32, z: f32) -> f32 {
    let hills = (fbm(x * 0.0016, z * 0.0016, 17, 4) - 0.5) * 2.0; // [-1,1]
    let valley_mask = 1.0 - (valley_dist(x, z) / 1600.0).clamp(0.0, 1.0);
    let gentle = 0.35 + 0.65 * (1.0 - valley_mask); // gentle in the valley
    let valley_h = 16.0 + hills * 26.0 * gentle;

    // Mountains in the north backdrop: ridged noise + a strong main peak
    let env = mountain_envelope(z);
    let peak_mask = 1.0 - (valley_dist(x, z) / 900.0).clamp(0.0, 1.0);
    let ridged_h = ridged(x * 0.00062 + 91.0, z * 0.00062 - 33.0, 5, 5);
    let center_d = (x - 2048.0).abs() / 1600.0;
    let lobe = 1.0 - center_d.clamp(0.0, 1.0);
    let peak = 340.0 * lobe * (0.55 + 0.45 * ridged_h) * env;
    let rolling_hills =
        (fbm(x * 0.0012 + 3.0, z * 0.0012 + 11.0, 41, 4) - 0.5) * 2.0 * 42.0 * (0.35 + 0.65 * env);

    let h = valley_h * (1.0 - env) + (34.0 + rolling_hills + peak).max(valley_h) * env;
    let _ = peak_mask;
    h
}

/// Slope (rise over 2*delta) by central differences.
pub fn terrain_slope(x: f32, z: f32) -> f32 {
    let d = 12.0;
    let hx = terrain_height(x + d, z) - terrain_height(x - d, z);
    let hz = terrain_height(x, z + d) - terrain_height(x, z - d);
    let grad = (hx * hx + hz * hz).sqrt() / (2.0 * d);
    grad
}

/// Forest density mask in [0,1] for the area around (x, z).
pub fn forest_density(x: f32, z: f32) -> f32 {
    let n = fbm(x * 0.00085 + 311.0, z * 0.00085 + 97.0, 23, 3);
    let mountain = mountain_envelope(z);
    let valley_mask = 1.0 - (valley_dist(x, z) / 1600.0).clamp(0.0, 1.0);
    let h = terrain_height(x, z);
    let slope = terrain_slope(x, z);
    let base = (n - 0.42) / 0.30; // gentle-ish falloff
    let forest = if slope < 0.42 && h < 150.0 { base } else { 0.0 };
    let forest = forest * (0.45 + 0.55 * valley_mask);
    let forest = forest * (1.0 - mountain);
    forest.clamp(0.0, 1.0)
}
