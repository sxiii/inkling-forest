//! Procedural heightmap: forest valley + high mountain backdrop at the north edge.
//! Pure functions (no rendering deps): shared by the world builder, collision,
//! placement, and the GI bake. Ported verbatim from v1.

use std::sync::OnceLock;

/// World size in metres (square).
pub const WORLD_SIZE: f32 = 4096.0;
pub const SNOW_FOREST_CENTER: (f32, f32) = (620.0, 980.0);
pub const STEPPE_CENTER: (f32, f32) = (3470.0, 3450.0);
pub const VOLCANO_CENTER: (f32, f32) = (850.0, 3480.0);
const LAVA_FLOW_RADIUS: f32 = 30.0;
const LAVA_CHANNEL_RADIUS: f32 = 34.0;
pub const BERRY_PATCHES: [(f32, f32, u8); 9] = [
    (1830.0, 2360.0, 0),
    (740.0, 1120.0, 0),
    (2970.0, 1650.0, 0),
    (1230.0, 3110.0, 0),
    (3060.0, 2500.0, 1),
    (2820.0, 1170.0, 2),
    (3300.0, 3230.0, 3),
    (1470.0, 2060.0, 4),
    (2570.0, 3480.0, 5),
];
pub const LAVA_ROUTE: [(f32, f32); 5] = [
    VOLCANO_CENTER,
    (920.0, 3530.0),
    (1030.0, 3600.0),
    (1155.0, 3690.0),
    (1290.0, 3780.0),
];
pub const RIVER_POINTS: [(f32, f32); 9] = [
    (2310.0, 1440.0),
    (2280.0, 1740.0),
    (2190.0, 2010.0),
    (2070.0, 2280.0),
    (2010.0, 2530.0),
    (2070.0, 2780.0),
    (2200.0, 3030.0),
    (2350.0, 3280.0),
    (2410.0, 3540.0),
];
pub const LAKE: (f32, f32, f32, f32) = (2010.0, 2530.0, 145.0, 108.0);
static RIVER_LEVELS: OnceLock<[f32; RIVER_POINTS.len()]> = OnceLock::new();
static LAKE_LEVEL: OnceLock<f32> = OnceLock::new();
static CRATER_POOL_LEVEL: OnceLock<f32> = OnceLock::new();

pub const WATERFALL_SEGMENT: usize = 0;
pub const WATERFALL_T: f32 = 0.48;
pub const WATERFALL_DROP: f32 = 9.0;
pub const WATERFALL_TRANSITION: f32 = 0.018;

#[inline]
fn hash2(ix: i32, iz: i32, seed: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(374761393)
        ^ (iz as u32).wrapping_mul(668265263)
        ^ seed.wrapping_mul(1220703125);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h = h ^ (h >> 16);
    h as f32 / u32::MAX as f32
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
    ((x - 2048.0).powi(2) + (z - 2400.0).powi(2)).sqrt()
}

fn mountain_envelope(z: f32) -> f32 {
    // full strength near the north edge (z ~ 0), fade out by z ~ 2600
    let t = (z - 350.0) / (2600.0 - 350.0);
    1.0 - t.clamp(0.0, 1.0)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn snow_biome_mask(x: f32, z: f32) -> f32 {
    let d = (x - SNOW_FOREST_CENTER.0).hypot(z - SNOW_FOREST_CENTER.1);
    1.0 - smoothstep(480.0, 850.0, d)
}

pub fn steppe_biome_mask(x: f32, z: f32) -> f32 {
    let d = (x - STEPPE_CENTER.0).hypot(z - STEPPE_CENTER.1);
    1.0 - smoothstep(520.0, 920.0, d)
}

pub fn volcano_biome_mask(x: f32, z: f32) -> f32 {
    let d = (x - VOLCANO_CENTER.0).hypot(z - VOLCANO_CENTER.1);
    1.0 - smoothstep(510.0, 900.0, d)
}

fn lava_nearest(x: f32, z: f32) -> (f32, f32) {
    let mut best = (f32::MAX, 0.0);
    for (segment, pair) in LAVA_ROUTE.windows(2).enumerate() {
        let (ax, az) = pair[0];
        let (bx, bz) = pair[1];
        let dx = bx - ax;
        let dz = bz - az;
        let t = (((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)).clamp(0.0, 1.0);
        let px = ax + dx * t;
        let pz = az + dz * t;
        let distance = (x - px).hypot(z - pz);
        if distance < best.0 {
            let route_level = terrain_height_unmodified(px, pz) - 1.8 - segment as f32 * 7.0;
            let level = if segment == 0 {
                let blend = smoothstep(0.0, 0.48, t);
                crater_pool_surface() * (1.0 - blend) + route_level * blend
            } else {
                route_level - t * 7.0
            };
            best = (distance, level);
        }
    }
    best
}

fn crater_pool_surface() -> f32 {
    *CRATER_POOL_LEVEL
        .get_or_init(|| terrain_height_unmodified(VOLCANO_CENTER.0, VOLCANO_CENTER.1) + 130.0)
}

pub fn lava_flow_height(x: f32, z: f32) -> Option<f32> {
    let (distance, level) = lava_nearest(x, z);
    (distance < LAVA_FLOW_RADIUS).then_some(level)
}

/// Height before the river, lake and enclosing ridge are applied.
pub fn base_terrain_height(x: f32, z: f32) -> f32 {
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
    let snow = snow_biome_mask(x, z);
    let snow_hills = fbm(x * 0.004 + 83.0, z * 0.004 - 21.0, 301, 4);
    let snowy_upland = 58.0 + (snow_hills - 0.5) * 46.0;
    let steppe = steppe_biome_mask(x, z);
    let steppe_roll = fbm(x * 0.0026 + 45.0, z * 0.0026 + 61.0, 144, 4);
    let dry_plain = 23.0 + (steppe_roll - 0.5) * 16.0;

    let volcano_dist = (x - VOLCANO_CENTER.0).hypot(z - VOLCANO_CENTER.1);
    let volcano_envelope = (1.0 - volcano_dist / 610.0).clamp(0.0, 1.0);
    let cone = 310.0 * volcano_envelope.powf(1.12);
    let crater = 190.0 * (1.0 - smoothstep(24.0, 104.0, volcano_dist));
    let rim = 44.0 * (-((volcano_dist - 112.0) / 25.0).powi(2)).exp();
    let volcanic_roughness =
        (fbm(x * 0.014 + 5.0, z * 0.014 - 8.0, 712, 4) - 0.5) * 28.0 * volcano_envelope;
    let crater_core = 1.0 - smoothstep(40.0, 64.0, volcano_dist);
    let flat_crater_floor = h.max(20.0) + 120.0;
    let volcanic_land = (h.max(20.0) + cone + rim + volcanic_roughness - crater)
        * (1.0 - crater_core)
        + flat_crater_floor * crater_core;
    let volcano = volcano_biome_mask(x, z);

    let h = h + (snowy_upland - h) * snow;
    let h = h + (dry_plain - h) * steppe;
    h + (volcanic_land - h) * volcano
}

fn terrain_height_unmodified(x: f32, z: f32) -> f32 {
    base_terrain_height(x, z)
}

fn river_nearest(x: f32, z: f32) -> (f32, f32) {
    let levels = river_levels();
    let mut best_distance = f32::MAX;
    let mut best_height = 0.0;
    let mut best_x = x;
    let mut best_z = z;
    for (i, pair) in RIVER_POINTS.windows(2).enumerate() {
        let (ax, az) = pair[0];
        let (bx, bz) = pair[1];
        let dx = bx - ax;
        let dz = bz - az;
        let t = (((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)).clamp(0.0, 1.0);
        let px = ax + dx * t;
        let pz = az + dz * t;
        let distance = (x - px).hypot(z - pz);
        if distance < best_distance {
            best_distance = distance;
            best_x = px;
            best_z = pz;
            let level = levels[i] + (levels[i + 1] - levels[i]) * t;
            let drop = if i == WATERFALL_SEGMENT {
                WATERFALL_DROP
                    * smoothstep(
                        WATERFALL_T - WATERFALL_TRANSITION,
                        WATERFALL_T + WATERFALL_TRANSITION,
                        t,
                    )
            } else {
                WATERFALL_DROP
            };
            best_height = level - drop;
        }
    }
    let river_surface = best_height.min(base_terrain_height(best_x, best_z) - 2.5);
    let lake_blend = 1.0 - smoothstep(1.0, 1.35, lake_radius(best_x, best_z));
    (
        best_distance,
        river_surface + (lake_level() - river_surface) * lake_blend,
    )
}

fn river_levels() -> &'static [f32; RIVER_POINTS.len()] {
    RIVER_LEVELS.get_or_init(|| {
        RIVER_POINTS.map(|(x, z)| {
            if lake_radius(x, z) <= 1.0 {
                lake_level()
            } else {
                base_terrain_height(x, z) - 2.8
            }
        })
    })
}

fn lake_level() -> f32 {
    *LAKE_LEVEL.get_or_init(|| {
        let (cx, cz, rx, rz) = LAKE;
        (0..128)
            .map(|i| {
                let angle = i as f32 / 128.0 * std::f32::consts::TAU;
                let radius = lake_footprint_extent(angle);
                base_terrain_height(
                    cx + angle.cos() * rx * radius,
                    cz + angle.sin() * rz * radius,
                )
            })
            .fold(f32::INFINITY, f32::min)
            - 0.5
    })
}

pub fn waterfall_location() -> (f32, f32) {
    let (ax, az) = RIVER_POINTS[WATERFALL_SEGMENT];
    let (bx, bz) = RIVER_POINTS[WATERFALL_SEGMENT + 1];
    (ax + (bx - ax) * WATERFALL_T, az + (bz - az) * WATERFALL_T)
}

pub fn waterfall_levels() -> (f32, f32) {
    let _ = river_levels();
    let (ax, az) = RIVER_POINTS[WATERFALL_SEGMENT];
    let (bx, bz) = RIVER_POINTS[WATERFALL_SEGMENT + 1];
    let before = WATERFALL_T - WATERFALL_TRANSITION;
    let after = WATERFALL_T + WATERFALL_TRANSITION;
    (
        river_nearest(ax + (bx - ax) * before, az + (bz - az) * before).1,
        river_nearest(ax + (bx - ax) * after, az + (bz - az) * after).1,
    )
}

fn lake_radius(x: f32, z: f32) -> f32 {
    let (cx, cz, rx, rz) = LAKE;
    let nx = (x - cx) / rx;
    let nz = (z - cz) / rz;
    let angle = nz.atan2(nx);
    nx.hypot(nz) / lake_footprint_extent(angle)
}

pub fn lake_footprint_extent(angle: f32) -> f32 {
    let (cx, cz, _, _) = LAKE;
    let inlet = RIVER_POINTS[3];
    let outlet = RIVER_POINTS[5];
    let inlet_angle = (inlet.1 - cz).atan2(inlet.0 - cx);
    let outlet_angle = (outlet.1 - cz).atan2(outlet.0 - cx);
    let angular_distance = |target: f32| {
        let delta = (angle - target).abs();
        delta.min(std::f32::consts::TAU - delta)
    };
    let lobe = |target: f32| {
        let spread = angular_distance(target) / 0.36;
        (-spread * spread).exp()
    };
    1.0 + 1.8 * lobe(inlet_angle).max(lobe(outlet_angle))
}

/// Water surface height; returns `None` outside the river/lake.
pub fn water_surface_height(x: f32, z: f32) -> Option<f32> {
    let radius = lake_radius(x, z);
    if radius <= 1.0 {
        return Some(lake_level());
    }
    let (distance, level) = river_nearest(x, z);
    (distance <= 48.0).then_some(level)
}

/// World-space terrain height, including carved water basins and a natural
/// mountain rim that hides the finite map boundary.
pub fn terrain_height(x: f32, z: f32) -> f32 {
    let base = base_terrain_height(x, z);

    let lake_r = lake_radius(x, z);
    let lake_carve = if lake_r < 1.0 {
        let level = lake_level();
        (base - (level - 6.5)).max(0.0) * (1.0 - smoothstep(0.72, 1.0, lake_r))
    } else {
        0.0
    };

    let (river_d, river_level) = river_nearest(x, z);
    let river_carve = if river_d < 48.0 {
        (base - (river_level - 5.0)).max(0.0) * (1.0 - smoothstep(30.0, 48.0, river_d))
    } else {
        0.0
    };

    let lava_carve = if volcano_biome_mask(x, z) > 0.0 {
        let lava = lava_nearest(x, z);
        if lava.0 < LAVA_CHANNEL_RADIUS {
            (base - (lava.1 - 5.0)).max(0.0) * (1.0 - smoothstep(20.0, LAVA_CHANNEL_RADIUS, lava.0))
        } else {
            0.0
        }
    } else {
        0.0
    };

    let crater_pool_distance = (x - VOLCANO_CENTER.0).hypot(z - VOLCANO_CENTER.1);
    let crater_pool_carve = if crater_pool_distance < 112.0 {
        (base - (crater_pool_surface() - 1.5)).max(0.0)
            * (1.0 - smoothstep(82.0, 112.0, crater_pool_distance))
    } else {
        0.0
    };

    base - lake_carve
        .max(river_carve)
        .max(lava_carve)
        .max(crater_pool_carve)
}

/// Slope (rise over 2*delta) by central differences.
pub fn terrain_slope(x: f32, z: f32) -> f32 {
    let d = 12.0;
    let hx = terrain_height(x + d, z) - terrain_height(x - d, z);
    let hz = terrain_height(x, z + d) - terrain_height(x, z - d);
    (hx * hx + hz * hz).sqrt() / (2.0 * d)
}

/// Forest density mask in [0,1] for the area around (x, z).
pub fn forest_density(x: f32, z: f32) -> f32 {
    let n = fbm(x * 0.00085 + 311.0, z * 0.00085 + 97.0, 23, 3);
    let mountain = mountain_envelope(z);
    let valley_mask = 1.0 - (valley_dist(x, z) / 1600.0).clamp(0.0, 1.0);
    let h = terrain_height(x, z);
    let lake_clear = lake_radius(x, z) < 1.55;
    let (river_distance, _) = river_nearest(x, z);
    let berry_clearing = BERRY_PATCHES
        .iter()
        .any(|&(bx, bz, _)| (x - bx).hypot(z - bz) < 32.0);
    let feature_clear = lake_clear
        || river_distance < 50.0
        || berry_clearing
        || (x - 1900.0).hypot(z - 1700.0) < 42.0
        || steppe_biome_mask(x, z) > 0.03
        || volcano_biome_mask(x, z) > 0.03;
    let slope = terrain_slope(x, z);
    let base = (n - 0.42) / 0.30; // gentle-ish falloff
    let snow_forest = snow_biome_mask(x, z) > 0.08 && h < 145.0;
    let forest = if slope < 0.42 && h < 150.0 && (!feature_clear || snow_forest) {
        if snow_forest { base.max(0.48) } else { base }
    } else {
        0.0
    };
    let forest = forest * (0.45 + 0.55 * valley_mask);
    let forest = forest * (1.0 - mountain) + snow_forest as u8 as f32 * 0.45;
    let volcano_dist = (x - VOLCANO_CENTER.0).hypot(z - VOLCANO_CENTER.1);
    let lava_clear = lava_nearest(x, z).0 < 46.0;
    let volcanic_woodland = 0.22
        * smoothstep(118.0, 200.0, volcano_dist)
        * (1.0 - smoothstep(430.0, 580.0, volcano_dist));
    let volcanic_woodland = if h < 285.0 && slope < 0.95 && !lava_clear {
        volcanic_woodland
    } else {
        0.0
    };
    if berry_clearing {
        0.0
    } else {
        forest.max(volcanic_woodland).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lake_and_river_have_water_surfaces_over_carved_beds() {
        for (x, z) in [(2010.0, 2530.0), (2310.0, 1440.0), (2200.0, 3030.0)] {
            let water = water_surface_height(x, z).expect("feature center must have water");
            assert!(terrain_height(x, z) < water);
            assert!(water - terrain_height(x, z) >= 1.0);
        }
    }

    #[test]
    fn lake_footprint_follows_the_river_inlet_and_outlet() {
        let level = lake_level();
        for &(x, z) in &[RIVER_POINTS[3], RIVER_POINTS[5]] {
            assert!(
                lake_radius(x, z) < 1.0,
                "lake should blend into river near ({x}, {z})"
            );
            assert!(terrain_height(x, z) < level);
        }
        assert!(lake_radius(LAKE.0 + LAKE.2 * 1.1, LAKE.1) > 1.0);
    }

    #[test]
    fn enlarged_waterways_have_deeper_beds_and_broader_channels() {
        let lake = water_surface_height(LAKE.0, LAKE.1).unwrap();
        assert!(lake - terrain_height(LAKE.0, LAKE.1) >= 6.0);

        let (x, z) = RIVER_POINTS[0];
        let river = water_surface_height(x, z).unwrap();
        assert!(river - terrain_height(x, z) >= 4.0);
        assert!(water_surface_height(x + 32.0, z + 3.2).is_some());
        assert!(water_surface_height(x + 50.0, z + 5.0).is_none());
    }

    #[test]
    fn river_stays_below_unmodified_ground_and_drops_at_the_waterfall() {
        for pair in RIVER_POINTS.windows(2) {
            let (ax, az) = pair[0];
            let (bx, bz) = pair[1];
            for step in 0..=32 {
                let t = step as f32 / 32.0;
                let x = ax + (bx - ax) * t;
                let z = az + (bz - az) * t;
                let water = water_surface_height(x, z).expect("river center must have water");
                assert!(
                    base_terrain_height(x, z) - water > 0.5,
                    "river surface is too close to the uncut ground at ({x}, {z})"
                );
            }
        }

        let (top, bottom) = waterfall_levels();
        assert!(
            top - bottom >= WATERFALL_DROP - 0.1,
            "drop was {}",
            top - bottom
        );
    }

    #[test]
    fn lake_level_is_below_terrain_around_its_shore() {
        let (cx, cz, rx, rz) = LAKE;
        let level = lake_level();
        for i in 0..128 {
            let angle = i as f32 / 128.0 * std::f32::consts::TAU;
            let x = cx + angle.cos() * rx;
            let z = cz + angle.sin() * rz;
            assert!(base_terrain_height(x, z) > level);
        }
    }

    #[test]
    fn river_bank_sample_is_carved_below_water() {
        let x = 2271.0447;
        let z = 1739.1045;
        let (distance, level) = river_nearest(x, z);
        let center_level = water_surface_height(2280.0, 1740.0).unwrap();
        assert!((level - center_level).abs() < 1.0);
        assert!(
            terrain_height(x, z) < level,
            "d={distance}, level={level}, base={}, terrain={}",
            base_terrain_height(x, z),
            terrain_height(x, z)
        );
    }

    #[test]
    fn river_flows_smoothly_into_the_lake() {
        let (ax, az) = RIVER_POINTS[3];
        let (bx, bz) = RIVER_POINTS[4];
        let steps = 300;
        let mut previous = water_surface_height(ax, az).unwrap();
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let x = ax + (bx - ax) * t;
            let z = az + (bz - az) * t;
            let current = water_surface_height(x, z).unwrap();
            assert!(
                (current - previous).abs() < 0.35,
                "river/lake connection has a height discontinuity at ({x}, {z})"
            );
            previous = current;
        }
    }

    #[test]
    fn new_biomes_have_distinct_height_and_vegetation_masks() {
        let (sx, sz) = SNOW_FOREST_CENTER;
        let (dx, dz) = STEPPE_CENTER;
        let (vx, vz) = VOLCANO_CENTER;
        assert!(snow_biome_mask(sx, sz) > 0.99);
        assert!(steppe_biome_mask(dx, dz) > 0.99);
        assert!(volcano_biome_mask(vx, vz) > 0.99);
        assert!(forest_density(sx, sz) > 0.05);
        assert_eq!(forest_density(dx, dz), 0.0);
        assert_eq!(forest_density(vx, vz), 0.0);
        assert!(base_terrain_height(vx, vz) > base_terrain_height(vx + 450.0, vz));
    }

    #[test]
    fn volcano_has_a_deep_crater_below_its_rim() {
        let (x, z) = VOLCANO_CENTER;
        let floor = base_terrain_height(x, z);
        let rim = base_terrain_height(x + 112.0, z);
        assert!(
            rim - floor > 100.0,
            "crater should be visibly lower than its rim, floor={floor}, rim={rim}"
        );
    }

    #[test]
    fn lava_channel_is_carved_below_the_flow_surface() {
        for (index, &(x, z)) in LAVA_ROUTE.iter().enumerate() {
            let (distance, surface) = lava_nearest(x, z);
            assert!(distance < 1.0);
            assert!(terrain_height(x, z) < surface);
            let clearance = surface - terrain_height(x, z);
            if index == 0 {
                assert!(clearance > 100.0, "lava should fill the crater basin");
            } else {
                assert!((clearance - 5.0).abs() < 0.01);
            }
        }
    }

    #[test]
    fn crater_lava_pool_has_a_carved_basin_below_its_surface() {
        let (cx, cz) = VOLCANO_CENTER;
        let surface = lava_nearest(cx, cz).1;
        for radius in [0.0, 12.0, 24.0, 30.0, 55.0, 78.0] {
            let ground = terrain_height(cx + radius, cz);
            assert!(
                (surface - ground) >= 1.4,
                "crater pool is buried at radius {radius}: surface={surface}, ground={ground}"
            );
        }
    }

    #[test]
    fn volcano_surroundings_have_sparse_trees_but_keep_the_crater_clear() {
        let (x, z) = VOLCANO_CENTER;
        assert_eq!(forest_density(x, z), 0.0);
        assert!(
            forest_density(x + 220.0, z) > 0.05,
            "sparse trees should extend onto the lower outer cone"
        );
        assert!(
            forest_density(x + 320.0, z) > 0.05,
            "the lower volcano slope should not form a completely barren ring"
        );
        let surrounding = forest_density(x + 360.0, z + 40.0);
        assert!(
            (0.05..0.35).contains(&surrounding),
            "volcano woodland should be sparse but present, got {surrounding}"
        );
    }

    #[test]
    fn lava_flow_surface_covers_the_widened_channel() {
        let (ax, az) = LAVA_ROUTE[2];
        let (bx, bz) = LAVA_ROUTE[3];
        let length = (bx - ax).hypot(bz - az);
        let normal = [-(bz - az) / length, (bx - ax) / length];
        let x = ax + (bx - ax) * 0.5;
        let z = az + (bz - az) * 0.5;
        assert!(lava_flow_height(x + normal[0] * 28.0, z + normal[1] * 28.0).is_some());
        assert!(lava_flow_height(x + normal[0] * 31.0, z + normal[1] * 31.0).is_none());
    }

    #[test]
    fn terrain_continues_smoothly_past_each_map_edge() {
        let boundaries = [
            ((0.5, 2048.0), (-20.0, 2048.0)),
            ((4095.5, 2048.0), (4116.0, 2048.0)),
            ((2048.0, 0.5), (2048.0, -20.0)),
            ((2048.0, 4095.5), (2048.0, 4116.0)),
        ];
        for ((ix, iz), (ox, oz)) in boundaries {
            let inside = terrain_height(ix, iz);
            let outside = terrain_height(ox, oz);
            assert!((inside - outside).abs() < 12.0);
        }
    }
}
