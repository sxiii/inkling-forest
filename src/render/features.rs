//! Static landscape landmarks: water, a cave entrance and oversized boulders.

use bevy::light::NotShadowCaster;
use bevy::mesh::Mesh3d;
use bevy::prelude::*;

use crate::render::world::{WorldAssets, mesh_from_out};
use crate::world::field::Field;
use crate::world::heightmap::{
    LAKE, LAVA_ROUTE, RIVER_POINTS, STEPPE_CENTER, VOLCANO_CENTER, WATERFALL_SEGMENT, WATERFALL_T,
    WATERFALL_TRANSITION, lava_flow_height, terrain_height, water_surface_height, waterfall_levels,
    waterfall_location,
};
use crate::world::mesh::{MeshOut, V3, kind, norm};

const WATER: f32 = 7.0;
const WATERFALL: f32 = 9.0;
const FOAM: f32 = 10.0;
const SPRAY: f32 = 11.0;
const LAVA: f32 = 12.0;

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
const CAVE: f32 = 8.0;
const ROCK: f32 = kind::ROCK;
const BOULDERS: [(f32, f32, f32, f32); 12] = [
    (1850.0, 1688.0, 9.0, 0.2),
    (1935.0, 1682.0, 12.0, 1.3),
    (1855.0, 1742.0, 8.0, 2.1),
    (2260.0, 1500.0, 14.0, 0.7),
    (2230.0, 1532.0, 10.0, 1.8),
    (2240.0, 2650.0, 19.0, 1.1),
    (2165.0, 2510.0, 13.0, 2.4),
    (1965.0, 2400.0, 11.0, 0.4),
    (2272.0, 1575.0, 5.0, 1.4),
    (2318.0, 1581.0, 6.5, 0.3),
    (2180.0, 1600.0, 3.8, 2.2),
    (2200.0, 1660.0, 4.4, 0.8),
];

fn vertex(mesh: &mut MeshOut, position: V3, normal: V3, color: [f32; 4], surface: f32) -> u32 {
    mesh.vertex(
        position,
        normal,
        color,
        [position[0] * 0.08, position[2] * 0.08],
        [surface, 0.0],
    )
}

fn water_vertex(
    mesh: &mut MeshOut,
    position: V3,
    normal: V3,
    color: [f32; 4],
    surface: f32,
    detail: f32,
) -> u32 {
    mesh.vertex(
        position,
        normal,
        color,
        [position[0] * 0.08, position[2] * 0.08],
        [surface, detail],
    )
}

fn lake_shore_radius(angle: f32, level: f32) -> f32 {
    let (cx, cz, rx, rz) = LAKE;
    let (sin, cos) = angle.sin_cos();
    let mut low = 0.72;
    let mut high = 1.0;
    for _ in 0..18 {
        let radius = (low + high) * 0.5;
        if terrain_height(cx + cos * rx * radius, cz + sin * rz * radius) < level {
            low = radius;
        } else {
            high = radius;
        }
    }
    low
}

fn lake_contains(x: f32, z: f32, level: f32) -> bool {
    let (cx, cz, rx, rz) = LAKE;
    let nx = (x - cx) / rx;
    let nz = (z - cz) / rz;
    let radius = nx.hypot(nz);
    let angle = nz.atan2(nx);
    radius < lake_shore_radius(angle, level) - 0.10
}

fn build_lake() -> MeshOut {
    let mut mesh = MeshOut::default();
    let (cx, cz, rx, rz) = LAKE;
    let y = water_surface_height(cx, cz).unwrap_or_else(|| terrain_height(cx, cz));
    const SEGMENTS: usize = 128;
    const RINGS: usize = 18;
    let shore_radii: Vec<f32> = (0..SEGMENTS)
        .map(|i| lake_shore_radius(i as f32 / SEGMENTS as f32 * std::f32::consts::TAU, y))
        .collect();
    let mut rings = Vec::with_capacity(RINGS);
    for ring in 0..RINGS {
        let fraction = (ring + 1) as f32 / RINGS as f32;
        let mut ids = Vec::with_capacity(SEGMENTS);
        for (i, &shoreline) in shore_radii.iter().enumerate() {
            let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            let radius = shoreline * fraction;
            let color = if ring < RINGS - 2 {
                [0.045, 0.19, 0.24, 1.0]
            } else {
                [0.065, 0.25, 0.30, 1.0]
            };
            ids.push(water_vertex(
                &mut mesh,
                [
                    cx + angle.cos() * rx * radius,
                    y,
                    cz + angle.sin() * rz * radius,
                ],
                [0.0, 1.0, 0.0],
                color,
                WATER,
                smoothstep(0.65, 1.0, fraction),
            ));
        }
        rings.push(ids);
    }
    let center = water_vertex(
        &mut mesh,
        [cx, y, cz],
        [0.0, 1.0, 0.0],
        [0.045, 0.19, 0.24, 1.0],
        WATER,
        0.0,
    );
    for i in 0..SEGMENTS {
        mesh.tri(center, rings[0][i], rings[0][(i + 1) % SEGMENTS]);
    }
    for ring in rings.windows(2) {
        for i in 0..SEGMENTS {
            let next = (i + 1) % SEGMENTS;
            mesh.tri(ring[0][i], ring[1][i], ring[0][next]);
            mesh.tri(ring[0][next], ring[1][i], ring[1][next]);
        }
    }
    mesh
}

fn build_river() -> MeshOut {
    let mut mesh = MeshOut::default();
    let across = [-9.0f32, -4.5, 0.0, 4.5, 9.0];
    let lake_level = water_surface_height(LAKE.0, LAKE.1).unwrap_or(terrain_height(LAKE.0, LAKE.1));
    for (segment, pair) in RIVER_POINTS.windows(2).enumerate() {
        let (ax, az) = pair[0];
        let (bx, bz) = pair[1];
        let dx = bx - ax;
        let dz = bz - az;
        let length = dx.hypot(dz);
        let steps = (length / 12.0).ceil() as usize;
        let mut rows = Vec::with_capacity(steps + 1);
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let x = ax + dx * t;
            let z = az + dz * t;
            let level = water_surface_height(x, z).unwrap_or(terrain_height(x, z)) + 0.04;
            let half_width = (7.8
                + (x * 0.013 + z * 0.009).sin() * 0.95
                + (t * std::f32::consts::TAU * 2.0 + segment as f32).sin() * 0.45)
                .clamp(6.4, 9.2);
            let mut row = Vec::with_capacity(across.len());
            for (i, offset) in across.iter().enumerate() {
                let offset = offset / 9.0 * half_width;
                let px = x + dz / length * offset;
                let pz = z - dx / length * offset;
                let tint = if i == 2 { 0.20 } else { 0.0 };
                row.push(water_vertex(
                    &mut mesh,
                    [px, level, pz],
                    [0.0, 1.0, 0.0],
                    [0.035 + tint, 0.17 + tint, 0.23 + tint, 1.0],
                    WATER,
                    offset.abs() / half_width,
                ));
            }
            rows.push((row, lake_contains(x, z, lake_level)));
        }
        for (row_index, row) in rows.windows(2).enumerate() {
            if row[0].1 || row[1].1 {
                continue;
            }
            let t0 = row_index as f32 / steps as f32;
            let t1 = (row_index + 1) as f32 / steps as f32;
            if segment == WATERFALL_SEGMENT
                && t0 <= WATERFALL_T + WATERFALL_TRANSITION
                && t1 >= WATERFALL_T - WATERFALL_TRANSITION
            {
                continue;
            }
            for i in 0..across.len() - 1 {
                mesh.tri(row[0].0[i], row[1].0[i], row[0].0[i + 1]);
                mesh.tri(row[0].0[i + 1], row[1].0[i], row[1].0[i + 1]);
            }
        }
    }
    mesh
}

fn build_waterfall() -> MeshOut {
    let mut mesh = MeshOut::default();
    let (x, z) = waterfall_location();
    let (top, bottom) = waterfall_levels();
    let (ax, az) = RIVER_POINTS[WATERFALL_SEGMENT];
    let (bx, bz) = RIVER_POINTS[WATERFALL_SEGMENT + 1];
    let length = (bx - ax).hypot(bz - az);
    let side = [-(bz - az) / length, (bx - ax) / length];
    let downstream = [(bx - ax) / length, (bz - az) / length];
    const COLUMNS: usize = 32;
    const ROWS: usize = 18;
    let mut rows = Vec::new();
    for row in 0..=ROWS {
        let t = row as f32 / ROWS as f32;
        let y = top + (bottom - top) * t;
        let half_width = 8.5 + t * 1.6;
        let mut ids = Vec::new();
        for column in 0..=COLUMNS {
            let u = column as f32 / COLUMNS as f32 * 2.0 - 1.0;
            let phase = row as f32 * 1.7 + column as f32 * 0.9;
            let ripple = phase.sin() * 0.42;
            let flow_offset = (u * 7.1 + t * 8.0).sin() * 0.65 + (u * 11.0 - t * 13.0).cos() * 0.24;
            let ragged_lip = (u * 8.3 + 0.4).sin() * 0.34;
            let ragged_base = (u * 6.7 + 1.1).cos() * 0.72;
            let y = y + ragged_lip * (1.0 - t) + ragged_base * t;
            let transition_length = length * WATERFALL_TRANSITION * 2.0;
            let flow_offset = flow_offset + (t - 0.5) * transition_length;
            let edge = (u.abs() * 0.92 + 0.08 * (column as f32 * 1.7).sin()).clamp(0.0, 1.0);
            ids.push(water_vertex(
                &mut mesh,
                [
                    x + side[0] * (u * half_width + ripple),
                    y,
                    z + side[1] * (u * half_width + ripple) + downstream[1] * flow_offset,
                ],
                [downstream[0], 0.0, downstream[1]],
                [
                    0.15 + edge * 0.08,
                    0.42 + edge * 0.12,
                    0.53 + edge * 0.13,
                    1.0,
                ],
                WATERFALL,
                t,
            ));
        }
        rows.push(ids);
    }
    for row in rows.windows(2) {
        for column in 0..COLUMNS {
            mesh.tri(row[0][column], row[1][column], row[0][column + 1]);
            mesh.tri(row[0][column + 1], row[1][column], row[1][column + 1]);
        }
    }
    mesh
}

fn build_splash_pool() -> MeshOut {
    let mut mesh = MeshOut::default();
    let (x, z) = waterfall_location();
    let (ax, az) = RIVER_POINTS[WATERFALL_SEGMENT];
    let (bx, bz) = RIVER_POINTS[WATERFALL_SEGMENT + 1];
    let length = (bx - ax).hypot(bz - az);
    let downstream = [(bx - ax) / length, (bz - az) / length];
    let across = [-downstream[1], downstream[0]];
    let center_x = x + downstream[0] * 13.0;
    let center_z = z + downstream[1] * 13.0;
    let center_y = water_surface_height(center_x, center_z).unwrap_or(waterfall_levels().1);
    const SEGMENTS: usize = 64;
    const RINGS: usize = 8;
    let center = water_vertex(
        &mut mesh,
        [center_x, center_y + 0.08, center_z],
        [0.0, 1.0, 0.0],
        [0.28, 0.57, 0.62, 1.0],
        FOAM,
        0.0,
    );
    let mut rings = Vec::with_capacity(RINGS);
    for ring in 0..RINGS {
        let radius = (ring + 1) as f32 / RINGS as f32;
        let mut ids = Vec::with_capacity(SEGMENTS);
        for i in 0..SEGMENTS {
            let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            let irregular =
                radius * (1.0 + 0.10 * (angle * 5.0).sin() + 0.045 * (angle * 9.0 + 0.7).cos());
            let across_offset = angle.cos() * 6.0 * irregular;
            let downstream_offset = angle.sin() * 14.0 * irregular;
            let x = center_x + across[0] * across_offset + downstream[0] * downstream_offset;
            let z = center_z + across[1] * across_offset + downstream[1] * downstream_offset;
            let y = water_surface_height(x, z).unwrap_or(center_y) + 0.08;
            ids.push(water_vertex(
                &mut mesh,
                [x, y, z],
                [0.0, 1.0, 0.0],
                [0.26, 0.54, 0.60, 1.0],
                FOAM,
                radius,
            ));
        }
        rings.push(ids);
    }
    for i in 0..SEGMENTS {
        mesh.tri(center, rings[0][i], rings[0][(i + 1) % SEGMENTS]);
    }
    for ring in rings.windows(2) {
        for i in 0..SEGMENTS {
            let next = (i + 1) % SEGMENTS;
            mesh.tri(ring[0][i], ring[1][i], ring[0][next]);
            mesh.tri(ring[0][next], ring[1][i], ring[1][next]);
        }
    }
    mesh
}

#[derive(Component)]
pub struct SprayDroplet {
    origin: Vec3,
    velocity: Vec3,
    phase: f32,
    scale: Vec3,
}

fn build_droplet() -> MeshOut {
    let mut mesh = MeshOut::default();
    let points = [
        [0.0, 0.5, 0.0],
        [0.0, -0.5, 0.0],
        [0.42, 0.0, 0.0],
        [-0.42, 0.0, 0.0],
        [0.0, 0.0, 0.36],
        [0.0, 0.0, -0.36],
    ];
    let ids: Vec<u32> = points
        .iter()
        .map(|point| {
            water_vertex(
                &mut mesh,
                *point,
                norm(*point),
                [0.45, 0.73, 0.79, 1.0],
                SPRAY,
                0.25,
            )
        })
        .collect();
    for (a, b, c) in [
        (0, 2, 4),
        (0, 5, 2),
        (0, 3, 5),
        (0, 4, 3),
        (1, 4, 2),
        (1, 2, 5),
        (1, 5, 3),
        (1, 3, 4),
    ] {
        mesh.tri(ids[a], ids[b], ids[c]);
    }
    mesh
}

fn append_boulder(mesh: &mut MeshOut, center: V3, radius: f32, seed: f32) {
    let base = mesh.positions.len() as u32;
    const RINGS: usize = 8;
    const SIDES: usize = 12;
    for ring in 0..=RINGS {
        let theta = ring as f32 / RINGS as f32 * std::f32::consts::PI;
        for side in 0..=SIDES {
            let phi = side as f32 / SIDES as f32 * std::f32::consts::TAU;
            let direction = [
                theta.sin() * phi.cos(),
                theta.cos(),
                theta.sin() * phi.sin(),
            ];
            let variation = 0.86 + 0.12 * (phi * 3.0 + seed).sin() * theta.sin().abs();
            let p = [
                center[0] + direction[0] * radius * variation,
                center[1] + direction[1] * radius * 0.62 * variation,
                center[2] + direction[2] * radius * variation,
            ];
            let n = norm([direction[0], direction[1] * 1.6, direction[2]]);
            let moss = if n[1] > 0.25 { 0.05 } else { 0.0 };
            vertex(mesh, p, n, [0.34 + moss, 0.33 + moss, 0.31, 1.0], ROCK);
        }
    }
    let row = (SIDES + 1) as u32;
    for ring in 0..RINGS as u32 {
        for side in 0..SIDES as u32 {
            let a = base + ring * row + side;
            mesh.tri(a, a + 1, a + row);
            mesh.tri(a + 1, a + row + 1, a + row);
        }
    }
}

fn build_boulders(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    for (x, z, radius, seed) in BOULDERS {
        let ground = field.height(x, z);
        append_boulder(&mut mesh, [x, ground + radius * 0.22, z], radius, seed);
    }
    mesh
}

fn append_dead_tree(mesh: &mut MeshOut, x: f32, z: f32, ground: f32, height: f32, seed: f32) {
    let lean_x = (seed * 3.7).sin() * height * 0.035;
    let lean_z = (seed * 5.3).cos() * height * 0.035;
    let trunk_path = [
        [x, ground, z],
        [x + lean_x * 0.18, ground + height * 0.34, z + lean_z * 0.18],
        [x + lean_x * 0.56, ground + height * 0.72, z + lean_z * 0.56],
        [x + lean_x, ground + height, z + lean_z],
    ];
    let trunk_radii = [
        height * 0.045,
        height * 0.034,
        height * 0.020,
        height * 0.004,
    ];
    mesh.tube(
        &trunk_path,
        &trunk_radii,
        7,
        |_, _| [0.30, 0.22, 0.15, 1.0],
        kind::BARK,
        1.0,
        true,
    );

    for branch in 0..7 {
        let fraction = 0.28 + branch as f32 * 0.085;
        let angle = seed + branch as f32 * 2.399_963_1;
        let base = [
            x + lean_x * fraction * fraction,
            ground + height * fraction,
            z + lean_z * fraction * fraction,
        ];
        let reach = height * (0.32 - fraction * 0.20);
        let end = [
            base[0] + angle.cos() * reach,
            base[1] + reach * (0.18 + (branch as f32 * 0.37).sin().abs() * 0.35),
            base[2] + angle.sin() * reach,
        ];
        let mid = [
            base[0] + (end[0] - base[0]) * 0.55,
            base[1] + (end[1] - base[1]) * 0.40,
            base[2] + (end[2] - base[2]) * 0.55,
        ];
        let path = [base, mid, end];
        let radii = [height * 0.014, height * 0.007, height * 0.0015];
        mesh.tube(
            &path,
            &radii,
            4,
            |i, _| {
                let fade = 1.0 - i as f32 * 0.12;
                [0.27 * fade, 0.19 * fade, 0.13 * fade, 1.0]
            },
            kind::BARK,
            1.0,
            false,
        );
    }
}

fn build_steppe_trees(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    const COUNT: usize = 96;
    for i in 0..COUNT {
        let angle = i as f32 * 2.399_963_1;
        let radius = 65.0 + ((i * 37 % 100) as f32) * 5.2;
        let x = STEPPE_CENTER.0 + angle.cos() * radius;
        let z = STEPPE_CENTER.1 + angle.sin() * radius * 0.78;
        let height = 6.0 + ((i * 19 % 100) as f32) * 0.075;
        append_dead_tree(&mut mesh, x, z, field.height(x, z), height, angle * 1.7);
    }
    mesh
}

fn lava_vertex(mesh: &mut MeshOut, position: V3) -> u32 {
    water_vertex(
        mesh,
        position,
        [0.0, 1.0, 0.0],
        [1.0, 0.19, 0.025, 1.0],
        LAVA,
        0.0,
    )
}

fn build_lava(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    let across = [-5.0f32, -2.0, 0.0, 2.0, 5.0];
    for (segment, pair) in LAVA_ROUTE.windows(2).enumerate() {
        let (ax, az) = pair[0];
        let (bx, bz) = pair[1];
        let dx = bx - ax;
        let dz = bz - az;
        let length = dx.hypot(dz);
        let steps = (length / 4.0).ceil() as usize;
        let mut rows = Vec::with_capacity(steps + 1);
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let x = ax + dx * t;
            let z = az + dz * t;
            let width = 8.0 + (t * 13.0 + segment as f32).sin() * 1.0;
            let row: Vec<u32> = across
                .iter()
                .map(|offset| {
                    let offset = offset / 5.0 * width;
                    let px = x + dz / length * offset;
                    let pz = z - dx / length * offset;
                    let y = lava_flow_height(px, pz)
                        .unwrap_or_else(|| field.height(px, pz) + 0.8)
                        .max(field.height(px, pz) + 0.35);
                    lava_vertex(&mut mesh, [px, y, pz])
                })
                .collect();
            rows.push(row);
        }
        for row in rows.windows(2) {
            for i in 0..across.len() - 1 {
                mesh.tri(row[0][i], row[1][i], row[0][i + 1]);
                mesh.tri(row[0][i + 1], row[1][i], row[1][i + 1]);
            }
        }
    }

    let (cx, cz) = VOLCANO_CENTER;
    const SEGMENTS: usize = 64;
    let pool_level = lava_flow_height(cx, cz).unwrap_or_else(|| field.height(cx, cz) + 0.8);
    let center = lava_vertex(
        &mut mesh,
        [cx, pool_level.max(field.height(cx, cz) + 0.35), cz],
    );
    let mut ring = Vec::with_capacity(SEGMENTS);
    for i in 0..SEGMENTS {
        let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let radius = 28.0 + 3.0 * (angle * 5.0).sin();
        let x = cx + angle.cos() * radius;
        let z = cz + angle.sin() * radius;
        let ripple = 0.18 * (angle * 7.0).sin();
        let y = (pool_level + ripple).max(field.height(x, z) + 0.35);
        ring.push(lava_vertex(&mut mesh, [x, y, z]));
    }
    for i in 0..SEGMENTS {
        mesh.tri(center, ring[i], ring[(i + 1) % SEGMENTS]);
    }
    mesh
}

fn build_cave(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    let (x, z) = (1890.0, 1705.0);
    let ground = field.height(x, z);
    let center_y = ground + 10.0;
    let face_z = z + 34.0;
    let dark = [
        vertex(
            &mut mesh,
            [x - 10.0, ground - 1.0, face_z],
            [0.0, 0.0, -1.0],
            [0.025, 0.035, 0.035, 1.0],
            CAVE,
        ),
        vertex(
            &mut mesh,
            [x + 10.0, ground - 1.0, face_z],
            [0.0, 0.0, -1.0],
            [0.025, 0.035, 0.035, 1.0],
            CAVE,
        ),
        vertex(
            &mut mesh,
            [x + 10.0, center_y + 2.0, face_z],
            [0.0, 0.0, -1.0],
            [0.025, 0.035, 0.035, 1.0],
            CAVE,
        ),
        vertex(
            &mut mesh,
            [x - 10.0, center_y + 2.0, face_z],
            [0.0, 0.0, -1.0],
            [0.025, 0.035, 0.035, 1.0],
            CAVE,
        ),
    ];
    mesh.tri(dark[0], dark[1], dark[2]);
    mesh.tri(dark[0], dark[2], dark[3]);

    const SEGMENTS: usize = 20;
    let base = mesh.positions.len() as u32;
    for i in 0..=SEGMENTS {
        let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let (sin, cos) = angle.sin_cos();
        let inner = [x + sin * 9.0, center_y + cos * 10.0, face_z - 0.5];
        let outer = [x + sin * 14.0, center_y + cos * 15.0, face_z];
        vertex(
            &mut mesh,
            inner,
            [0.0, 0.0, 1.0],
            [0.025, 0.035, 0.035, 1.0],
            CAVE,
        );
        vertex(
            &mut mesh,
            outer,
            [0.0, 0.0, 1.0],
            [0.27, 0.25, 0.23, 1.0],
            CAVE,
        );
    }
    for i in 0..SEGMENTS as u32 {
        let a = base + i * 2;
        mesh.tri(a, a + 1, a + 2);
        mesh.tri(a + 1, a + 3, a + 2);
    }
    mesh
}

fn spawn_feature_mesh(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<crate::render::material::ForestMaterial>,
    mesh: MeshOut,
) {
    commands.spawn((
        Mesh3d(meshes.add(mesh_from_out(&mesh))),
        MeshMaterial3d(material.clone()),
        Transform::default(),
        NotShadowCaster,
    ));
}

pub fn spawn_landmarks(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    world: Res<WorldAssets>,
) {
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.water_material,
        build_lake(),
    );
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.water_material,
        build_river(),
    );
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.water_material,
        build_waterfall(),
    );
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.water_material,
        build_splash_pool(),
    );
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.water_material,
        build_lava(&world.field),
    );
    let (fall_x, fall_z) = waterfall_location();
    let (ax, az) = RIVER_POINTS[WATERFALL_SEGMENT];
    let (bx, bz) = RIVER_POINTS[WATERFALL_SEGMENT + 1];
    let length = (bx - ax).hypot(bz - az);
    let downstream = Vec3::new((bx - ax) / length, 0.0, (bz - az) / length);
    let center = Vec3::new(fall_x, waterfall_levels().1 + 0.2, fall_z) + downstream * 13.0;
    let droplet_mesh = meshes.add(mesh_from_out(&build_droplet()));
    for i in 0..40 {
        let angle = i as f32 * 2.399_963_1;
        let spread = 1.0 + (i % 5) as f32 * 0.7;
        let origin = center + Vec3::new(angle.cos() * spread, 0.0, angle.sin() * spread);
        let velocity = Vec3::new(
            angle.cos() * (1.5 + spread * 0.4),
            4.0 + (i % 6) as f32,
            angle.sin() * (1.5 + spread * 0.4),
        );
        let scale = Vec3::new(
            0.09 + (i % 3) as f32 * 0.045,
            0.16 + (i % 4) as f32 * 0.055,
            0.09 + (i % 3) as f32 * 0.045,
        );
        commands.spawn((
            Mesh3d(droplet_mesh.clone()),
            MeshMaterial3d(world.water_material.clone()),
            Transform::from_translation(origin).with_scale(scale),
            NotShadowCaster,
            SprayDroplet {
                origin,
                velocity,
                phase: i as f32 * 0.051,
                scale,
            },
        ));
    }
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.material,
        build_boulders(&world.field),
    );
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.material,
        build_steppe_trees(&world.field),
    );
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.material,
        build_cave(&world.field),
    );
}

pub fn animate_water(
    time: Res<Time>,
    world: Res<WorldAssets>,
    mut materials: ResMut<Assets<crate::render::material::ForestMaterial>>,
    mut droplets: Query<(&mut Transform, &SprayDroplet)>,
) {
    let mut material = materials
        .get_mut(&world.water_material)
        .expect("world water material must remain available");
    material.water_time.x = time.elapsed_secs();

    for (mut transform, droplet) in &mut droplets {
        let age = (time.elapsed_secs() + droplet.phase).rem_euclid(1.25);
        transform.translation =
            droplet.origin + droplet.velocity * age + Vec3::new(0.0, -4.9 * age * age, 0.0);
        let alive = (age < 0.92 && transform.translation.y > droplet.origin.y - 0.1) as u8 as f32;
        transform.scale = droplet.scale * alive;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lake_footprint_covers_its_center_but_not_the_outer_bank() {
        let level = water_surface_height(LAKE.0, LAKE.1).unwrap_or(terrain_height(LAKE.0, LAKE.1));
        assert!(lake_contains(LAKE.0, LAKE.1, level));
        assert!(!lake_contains(LAKE.0 + LAKE.2 * 1.1, LAKE.1, level));
    }

    #[test]
    fn lake_and_river_meshes_have_expected_geometry() {
        let lake = build_lake();
        let river = build_river();
        let waterfall = build_waterfall();
        let splash = build_splash_pool();
        assert!(lake.triangle_count() > 4_000);
        assert!(river.triangle_count() > 1_000);
        assert!(waterfall.triangle_count() > 1_000);
        assert!(splash.triangle_count() > 500);
        assert!(lake.positions.iter().all(|p| p[1].is_finite()));
        assert!(river.positions.iter().all(|p| p[1].is_finite()));
        assert!(waterfall.positions.iter().all(|p| p[1].is_finite()));
        for position in lake
            .positions
            .iter()
            .chain(&river.positions)
            .chain(&waterfall.positions)
            .chain(&splash.positions)
        {
            assert!(
                terrain_height(position[0], position[2]) < position[1],
                "water mesh intersects or lies below terrain at {position:?}; ground is {}",
                terrain_height(position[0], position[2])
            );
        }
    }

    #[test]
    fn cave_entrance_and_large_boulders_are_generated() {
        let field = Field::build();
        let cave = build_cave(&field);
        let rocks = build_boulders(&field);
        assert!(cave.triangle_count() >= 40);
        assert!(rocks.triangle_count() >= 1_000);
        for (x, z, _, _) in BOULDERS {
            assert!(
                water_surface_height(x, z).is_none(),
                "boulder at ({x}, {z}) must be on dry ground"
            );
            assert!(field.height(x, z).is_finite());
        }
    }

    #[test]
    fn steppe_skeletons_are_grounded_and_leafless() {
        let field = Field::build();
        let trees = build_steppe_trees(&field);
        assert!(trees.triangle_count() > 2_000);
        let (x, z) = STEPPE_CENTER;
        assert!(crate::world::heightmap::steppe_biome_mask(x, z) > 0.99);
        assert_eq!(crate::world::heightmap::forest_density(x, z), 0.0);
        assert!(
            trees
                .positions
                .iter()
                .all(|position| position[1].is_finite())
        );
        for position in trees.positions.iter().step_by(7) {
            assert!(
                position[1] >= field.height(position[0], position[2]) - 0.05,
                "dead tree branch rooted below/above ground at {position:?}"
            );
        }
    }

    #[test]
    fn lava_flow_mesh_tracks_its_carved_channel() {
        let field = Field::build();
        let lava = build_lava(&field);
        assert!(lava.triangle_count() > 500);
        for position in &lava.positions {
            let clearance = position[1] - field.height(position[0], position[2]);
            assert!(
                (0.1..=12.0).contains(&clearance),
                "lava surface clearance {clearance} is invalid at {position:?}"
            );
            let on_flow_centerline = LAVA_ROUTE.windows(2).any(|pair| {
                let (ax, az) = pair[0];
                let (bx, bz) = pair[1];
                let dx = bx - ax;
                let dz = bz - az;
                let t = (((position[0] - ax) * dx + (position[2] - az) * dz) / (dx * dx + dz * dz))
                    .clamp(0.0, 1.0);
                (position[0] - (ax + dx * t)).hypot(position[2] - (az + dz * t)) < 0.5
            });
            if on_flow_centerline {
                assert!(
                    clearance <= 8.0,
                    "lava centerline is too far above its bed at {position:?}"
                );
            }
        }
    }
}
