//! Static landscape landmarks: water, a cave entrance and oversized boulders.

use bevy::light::NotShadowCaster;
use bevy::mesh::Mesh3d;
use bevy::prelude::*;

use crate::render::world::{WorldAssets, mesh_from_out};
use crate::world::field::Field;
use crate::world::heightmap::{
    BERRY_PATCHES, LAKE, LAVA_ROUTE, RIVER_POINTS, STEPPE_CENTER, VOLCANO_CENTER,
    WATERFALL_SEGMENT, WATERFALL_T, WATERFALL_TRANSITION, lake_footprint_extent, lava_flow_height,
    terrain_height, water_surface_height, waterfall_levels, waterfall_location,
};
use crate::world::mesh::{MeshOut, V3, kind, norm};

const WATER: f32 = 7.0;
const LAKE_WATER: f32 = 13.0;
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
const PATH_WIDTH: f32 = 1.62;
const VOLCANO_PATH_WIDTH: f32 = 1.82;
const BOULDERS: [(f32, f32, f32, f32); 12] = [
    (1850.0, 1688.0, 9.0, 0.2),
    (1935.0, 1682.0, 12.0, 1.3),
    (1855.0, 1742.0, 8.0, 2.1),
    (2380.0, 1490.0, 14.0, 0.7),
    (2230.0, 1532.0, 10.0, 1.8),
    (2240.0, 2650.0, 19.0, 1.1),
    (2165.0, 2510.0, 13.0, 2.4),
    (1930.0, 2370.0, 11.0, 0.4),
    (2370.0, 1610.0, 5.0, 1.4),
    (2440.0, 1590.0, 6.5, 0.3),
    (2180.0, 1600.0, 3.8, 2.2),
    (2200.0, 1660.0, 4.4, 0.8),
];
const CHESTS: [(f32, f32); 3] = [(1900.0, 2700.0), (640.0, 1050.0), (3380.0, 3380.0)];
const PATHS: [&[(f32, f32)]; 3] = [
    &[
        (2180.0, 2900.0),
        (2140.0, 2860.0),
        (2080.0, 2810.0),
        (2030.0, 2772.0),
        (1975.0, 2752.0),
        CHESTS[0],
    ],
    &[
        (1650.0, 3260.0),
        (1550.0, 3310.0),
        (1450.0, 3390.0),
        (1340.0, 3335.0),
        (1230.0, 3290.0),
        (1130.0, 3260.0),
        (1030.0, 3268.0),
        (940.0, 3295.0),
        (870.0, 3360.0),
    ],
    &[
        (1650.0, 850.0),
        (1520.0, 840.0),
        (1380.0, 870.0),
        (1260.0, 920.0),
        (1110.0, 940.0),
        (1000.0, 980.0),
        (850.0, 1010.0),
        (720.0, 1030.0),
        (600.0, 1090.0),
    ],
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
    let mut low = 0.0;
    let mut high = lake_footprint_extent(angle) + 0.55;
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
    radius < lake_shore_radius(angle, level) - 0.03
}

fn river_bank_distance(
    field: &Field,
    x: f32,
    z: f32,
    normal: [f32; 2],
    side: f32,
    level: f32,
) -> f32 {
    let ground_at = |distance: f32| {
        field.height(
            x + normal[0] * side * distance,
            z + normal[1] * side * distance,
        )
    };
    let mut previous = 0.0;
    for distance in (2..=48).step_by(2) {
        let distance = distance as f32;
        if ground_at(distance) >= level + 0.7 {
            let mut low = previous;
            let mut high = distance;
            for _ in 0..8 {
                let middle = (low + high) * 0.5;
                if ground_at(middle) < level + 0.7 {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            return (low + high) * 0.5;
        }
        previous = distance;
    }
    48.0
}

fn build_lake() -> MeshOut {
    let mut mesh = MeshOut::default();
    let (cx, cz, rx, rz) = LAKE;
    let y = water_surface_height(cx, cz).unwrap_or_else(|| terrain_height(cx, cz));
    const SEGMENTS: usize = 192;
    const RINGS: usize = 24;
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
                LAKE_WATER,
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
        LAKE_WATER,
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

fn build_river(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    const ACROSS: [f32; 9] = [-1.0, -0.78, -0.54, -0.28, 0.0, 0.28, 0.54, 0.78, 1.0];
    let lake_level = water_surface_height(LAKE.0, LAKE.1).unwrap_or(terrain_height(LAKE.0, LAKE.1));
    let mut distance_along = 0.0;
    let mut rows = Vec::new();
    for (segment, pair) in RIVER_POINTS.windows(2).enumerate() {
        let (ax, az) = pair[0];
        let (bx, bz) = pair[1];
        let dx = bx - ax;
        let dz = bz - az;
        let length = dx.hypot(dz);
        let steps = (length / 6.0).ceil() as usize;
        for step in 0..=steps {
            if segment > 0 && step == 0 {
                continue;
            }
            let t = step as f32 / steps as f32;
            let x = ax + dx * t;
            let z = az + dz * t;
            let level = water_surface_height(x, z).unwrap_or(terrain_height(x, z)) + 0.04;
            let width_variation = (x * 0.013 + z * 0.009).sin() * 1.2
                + (t * std::f32::consts::TAU * 2.0 + segment as f32).sin() * 0.55;
            let segment_tangent = [dx / length, dz / length];
            let mut centerline_tangent = segment_tangent;
            if t < 0.15 && segment > 0 {
                let previous = RIVER_POINTS[segment - 1];
                let joint = RIVER_POINTS[segment];
                let previous_length = (joint.0 - previous.0).hypot(joint.1 - previous.1);
                let previous_tangent = [
                    (joint.0 - previous.0) / previous_length,
                    (joint.1 - previous.1) / previous_length,
                ];
                let joint_tangent = [
                    previous_tangent[0] + segment_tangent[0],
                    previous_tangent[1] + segment_tangent[1],
                ];
                let joint_length = joint_tangent[0].hypot(joint_tangent[1]);
                let blend = smoothstep(0.0, 0.15, t);
                centerline_tangent = [
                    joint_tangent[0] / joint_length * (1.0 - blend) + segment_tangent[0] * blend,
                    joint_tangent[1] / joint_length * (1.0 - blend) + segment_tangent[1] * blend,
                ];
            } else if t > 0.85 && segment + 2 < RIVER_POINTS.len() {
                let joint = RIVER_POINTS[segment + 1];
                let next = RIVER_POINTS[segment + 2];
                let next_length = (next.0 - joint.0).hypot(next.1 - joint.1);
                let next_tangent = [
                    (next.0 - joint.0) / next_length,
                    (next.1 - joint.1) / next_length,
                ];
                let joint_tangent = [
                    segment_tangent[0] + next_tangent[0],
                    segment_tangent[1] + next_tangent[1],
                ];
                let joint_length = joint_tangent[0].hypot(joint_tangent[1]);
                let blend = smoothstep(0.85, 1.0, t);
                centerline_tangent = [
                    segment_tangent[0] * (1.0 - blend) + joint_tangent[0] / joint_length * blend,
                    segment_tangent[1] * (1.0 - blend) + joint_tangent[1] / joint_length * blend,
                ];
            }
            let tangent_length = centerline_tangent[0].hypot(centerline_tangent[1]);
            centerline_tangent[0] /= tangent_length;
            centerline_tangent[1] /= tangent_length;
            let normal = [-centerline_tangent[1], centerline_tangent[0]];
            let left_width = river_bank_distance(field, x, z, normal, -1.0, level);
            let right_width = river_bank_distance(field, x, z, normal, 1.0, level);
            let left_width = (left_width + width_variation).clamp(20.0, 48.0);
            let right_width = (right_width + width_variation).clamp(20.0, 48.0);
            let river_distance = distance_along + length * t;
            let mut row = Vec::with_capacity(ACROSS.len());
            for (i, across) in ACROSS.iter().enumerate() {
                let offset = if *across < 0.0 {
                    *across * left_width
                } else {
                    *across * right_width
                };
                let px = x + normal[0] * offset;
                let pz = z + normal[1] * offset;
                let lateral = offset
                    / if offset < 0.0 {
                        left_width
                    } else {
                        right_width
                    };
                let tint = if i == 4 { 0.20 } else { 0.0 };
                let bank_height = field.height(px, pz).max(terrain_height(px, pz)) + 0.05;
                let surface_height = if across.abs() > 0.75 {
                    (level + 0.25).max(bank_height)
                } else {
                    level + 0.25
                };
                let index = mesh.vertex(
                    [px, surface_height, pz],
                    [0.0, 1.0, 0.0],
                    [0.035 + tint, 0.17 + tint, 0.23 + tint, 1.0],
                    [river_distance * 0.055, 1.5 + lateral * 0.9],
                    [
                        WATER,
                        offset.abs()
                            / if offset < 0.0 {
                                left_width
                            } else {
                                right_width
                            },
                    ],
                );
                row.push(index);
            }
            let waterfall_gap = segment == WATERFALL_SEGMENT
                && (t - WATERFALL_T).abs() <= WATERFALL_TRANSITION + 0.012;
            rows.push((row, lake_contains(x, z, lake_level) || waterfall_gap));
        }
        distance_along += length;
    }
    for pair in rows.windows(2) {
        if pair[0].1 || pair[1].1 {
            continue;
        }
        for i in 0..ACROSS.len() - 1 {
            mesh.tri(pair[0].0[i], pair[1].0[i], pair[0].0[i + 1]);
            mesh.tri(pair[0].0[i + 1], pair[1].0[i], pair[1].0[i + 1]);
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
        let half_width = 9.6 + t * 1.8;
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
                [0.78, 0.92, 0.98, 1.0],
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

fn spawn_spray_cluster(
    commands: &mut Commands,
    droplet_mesh: &Handle<Mesh>,
    material: &Handle<crate::render::material::ForestMaterial>,
    center: Vec3,
    downstream: Vec3,
    seed: usize,
    count: usize,
) {
    let across = Vec3::new(-downstream.z, 0.0, downstream.x);
    for i in 0..count {
        let index = seed + i;
        let angle = index as f32 * 2.399_963_1;
        let spread = 0.8 + (index % 7) as f32 * 0.58;
        let origin = center
            + across * angle.cos() * spread
            + downstream * angle.sin() * spread * 0.65
            + Vec3::Y * ((index % 5) as f32 * 0.08);
        let velocity = across * angle.cos() * (1.0 + spread * 0.38)
            + downstream * angle.sin() * (1.4 + spread * 0.32)
            + Vec3::Y * (4.2 + (index % 7) as f32 * 0.72);
        let scale = Vec3::new(
            0.72 + (index % 3) as f32 * 0.18,
            0.88 + (index % 4) as f32 * 0.2,
            0.72 + (index % 3) as f32 * 0.18,
        );
        commands.spawn((
            Mesh3d(droplet_mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(origin).with_scale(scale),
            NotShadowCaster,
            SprayDroplet {
                origin,
                velocity,
                phase: index as f32 * 0.037,
                scale,
            },
        ));
    }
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

fn append_dead_tree(
    mesh: &mut MeshOut,
    x: f32,
    z: f32,
    ground: f32,
    height: f32,
    seed: f32,
    crown: usize,
) {
    let lean = if crown == 3 { 0.11 } else { 0.035 };
    let lean_x = (seed * 3.7).sin() * height * lean;
    let lean_z = (seed * 5.3).cos() * height * lean;
    let bend = if crown == 2 { 0.035 } else { 0.012 };
    let trunk_path = [
        [x, ground, z],
        [
            x + lean_x * 0.18 + (seed * 2.1).sin() * height * bend,
            ground + height * 0.34,
            z + lean_z * 0.18,
        ],
        [
            x + lean_x * 0.56,
            ground + height * 0.72,
            z + lean_z * 0.56 + (seed * 1.3).cos() * height * bend,
        ],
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

    let (branch_count, lower, upper) = match crown {
        0 => (9, 0.22, 0.88),  // open candelabra crown
        1 => (11, 0.46, 0.80), // broad, flat-topped umbrella
        2 => (6, 0.35, 0.94),  // forked, irregular crown with several leaders
        3 => (8, 0.20, 0.76),  // wind-swept, one-sided crown
        _ => (7, 0.28, 0.79),
    };
    for branch in 0..branch_count {
        let spread = if branch_count > 1 {
            branch as f32 / (branch_count - 1) as f32
        } else {
            0.5
        };
        let fraction = lower + spread * (upper - lower);
        let angle = seed + branch as f32 * 2.399_963_1;
        let base = [
            x + lean_x * fraction * fraction,
            ground + height * fraction,
            z + lean_z * fraction * fraction,
        ];
        let reach_scale = match crown {
            0 => 0.33 - fraction * 0.12,
            1 => 0.46 - fraction * 0.12,
            2 => 0.28 - fraction * 0.08,
            3 => 0.43 - fraction * 0.20,
            _ => 0.32 - fraction * 0.20,
        };
        let reach = height * reach_scale;
        let upward = match crown {
            0 => 0.20 + (branch as f32 * 0.43).sin().abs() * 0.40,
            1 => 0.03 + (branch as f32 * 0.7).sin().abs() * 0.13,
            2 => 0.28 + (branch as f32 * 0.83).sin().abs() * 0.72,
            3 => 0.10 + (branch as f32 * 0.31).sin().abs() * 0.22,
            _ => 0.18 + (branch as f32 * 0.37).sin().abs() * 0.35,
        };
        let windward = if crown == 3 { -0.5 } else { 0.0 };
        let end = [
            base[0] + angle.cos() * reach + windward * lean_x,
            base[1] + reach * upward,
            base[2] + angle.sin() * reach + windward * lean_z,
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

        if crown == 2 || (crown == 0 && branch % 2 == 0) {
            let twig_angle = angle + 1.2;
            let twig_end = [
                end[0] + twig_angle.cos() * reach * 0.30,
                end[1] + height * 0.035,
                end[2] + twig_angle.sin() * reach * 0.30,
            ];
            mesh.tube(
                &[mid, end, twig_end],
                &[height * 0.006, height * 0.0025, height * 0.0007],
                4,
                |_, _| [0.24, 0.17, 0.12, 1.0],
                kind::BARK,
                1.0,
                false,
            );
        }
    }
}

fn build_steppe_trees(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    const COUNT: usize = 560;
    for i in 0..COUNT {
        let angle = i as f32 * 2.399_963_1;
        let radius = 90.0 + ((i * 73 % 1000) as f32) * 0.72;
        let x = STEPPE_CENTER.0 + angle.cos() * radius * 1.12;
        let z = STEPPE_CENTER.1 + angle.sin() * radius * 0.82;
        let height = 7.0 + ((i * 47 % 100) as f32) * 0.11;
        let crown = (i * 7 + i / 5) % 4;
        append_dead_tree(
            &mut mesh,
            x,
            z,
            field.height(x, z),
            height,
            angle * 1.7 + i as f32 * 0.13,
            crown,
        );
    }
    mesh
}

fn path_curve(route: &[(f32, f32)], segment: usize, t: f32) -> (f32, f32) {
    let p1 = route[segment];
    let p2 = route[segment + 1];
    let p0 = route[segment.saturating_sub(1)];
    let p3 = route[(segment + 2).min(route.len() - 1)];
    let t2 = t * t;
    let t3 = t2 * t;
    let interpolate = |a: f32, b: f32, c: f32, d: f32| {
        0.5 * (2.0 * b
            + (-a + c) * t
            + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
            + (-a + 3.0 * b - 3.0 * c + d) * t3)
    };
    (
        interpolate(p0.0, p1.0, p2.0, p3.0),
        interpolate(p0.1, p1.1, p2.1, p3.1),
    )
}

fn build_paths(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    const ACROSS: [f32; 3] = [-1.0, 0.0, 1.0];
    for (route_index, route) in PATHS.iter().enumerate() {
        let half_width = if route_index == 1 {
            VOLCANO_PATH_WIDTH
        } else {
            PATH_WIDTH
        };
        let mut rows: Vec<[u32; 3]> = Vec::new();
        for segment in 0..route.len() - 1 {
            let length = (route[segment + 1].0 - route[segment].0)
                .hypot(route[segment + 1].1 - route[segment].1);
            let steps = (length / 2.5).ceil() as usize;
            for step in 0..steps {
                let t = step as f32 / steps as f32;
                let (x, z) = path_curve(route, segment, t);
                let before = path_curve(route, segment, (t - 0.01).max(0.0));
                let after = path_curve(route, segment, (t + 0.01).min(1.0));
                let dx = after.0 - before.0;
                let dz = after.1 - before.1;
                let tangent_length = dx.hypot(dz).max(1e-4);
                let mut row = [0; 3];
                for (column, across) in ACROSS.iter().enumerate() {
                    let offset = across * half_width;
                    let px = x - dz / tangent_length * offset;
                    let pz = z + dx / tangent_length * offset;
                    let color = if column == 1 {
                        [0.30, 0.20, 0.105, 1.0]
                    } else {
                        [0.24, 0.16, 0.085, 1.0]
                    };
                    row[column] = vertex(
                        &mut mesh,
                        [px, field.height(px, pz) + 0.09, pz],
                        field.normal(px, pz),
                        color,
                        kind::TERRAIN,
                    );
                }
                rows.push(row);
            }
        }
        let last_segment = route.len() - 2;
        let (x, z) = path_curve(route, last_segment, 1.0);
        let before = path_curve(route, last_segment, 0.99);
        let dx = x - before.0;
        let dz = z - before.1;
        let tangent_length = dx.hypot(dz).max(1e-4);
        let mut row = [0; 3];
        for (column, across) in ACROSS.iter().enumerate() {
            let offset = across * half_width;
            let px = x - dz / tangent_length * offset;
            let pz = z + dx / tangent_length * offset;
            let color = if column == 1 {
                [0.30, 0.20, 0.105, 1.0]
            } else {
                [0.24, 0.16, 0.085, 1.0]
            };
            row[column] = vertex(
                &mut mesh,
                [px, field.height(px, pz) + 0.09, pz],
                field.normal(px, pz),
                color,
                kind::TERRAIN,
            );
        }
        rows.push(row);
        for pair in rows.windows(2) {
            for across in 0..ACROSS.len() - 1 {
                mesh.tri(pair[0][across], pair[1][across], pair[0][across + 1]);
                mesh.tri(pair[0][across + 1], pair[1][across], pair[1][across + 1]);
            }
        }
    }
    mesh
}

fn append_ellipsoid(mesh: &mut MeshOut, center: V3, radii: V3, color: [f32; 4], surface: f32) {
    const RINGS: usize = 6;
    const SIDES: usize = 8;
    let mut rows = Vec::with_capacity(RINGS + 1);
    for ring in 0..=RINGS {
        let theta = ring as f32 / RINGS as f32 * std::f32::consts::PI;
        let mut row = Vec::with_capacity(SIDES + 1);
        for side in 0..=SIDES {
            let phi = side as f32 / SIDES as f32 * std::f32::consts::TAU;
            let normal = norm([
                theta.sin() * phi.cos(),
                theta.cos(),
                theta.sin() * phi.sin(),
            ]);
            let point = [
                center[0] + normal[0] * radii[0],
                center[1] + normal[1] * radii[1],
                center[2] + normal[2] * radii[2],
            ];
            row.push(mesh.vertex(
                point,
                normal,
                color,
                [side as f32 / SIDES as f32, ring as f32 / RINGS as f32],
                [surface, 0.0],
            ));
        }
        rows.push(row);
    }
    for pair in rows.windows(2) {
        for side in 0..SIDES {
            mesh.tri(pair[0][side], pair[0][side + 1], pair[1][side]);
            mesh.tri(pair[0][side + 1], pair[1][side + 1], pair[1][side]);
        }
    }
}

fn berry_color(kind: u8) -> [f32; 4] {
    let color = match kind {
        0 => [0.045, 0.032, 0.095],
        1 => [0.045, 0.14, 0.46],
        2 => [0.56, 0.035, 0.025],
        3 => [0.82, 0.44, 0.035],
        4 => [0.34, 0.035, 0.28],
        _ => [0.68, 0.055, 0.12],
    };
    [color[0], color[1], color[2], 1.0]
}

fn append_berry_shrub(
    mesh: &mut MeshOut,
    field: &Field,
    x: f32,
    z: f32,
    fruit_kind: u8,
    seed: f32,
    size: f32,
    variant: usize,
) {
    let ground = field.height(x, z);
    let lobe_count = 4 + variant % 3;
    for lobe in 0..lobe_count {
        let angle = seed + lobe as f32 * 2.399_963_1;
        let spread = size * (0.25 + (lobe * 17 % 10) as f32 * 0.035);
        let lobe_height = 0.52 + (lobe * 29 % 10) as f32 * 0.045;
        let center = [
            x + angle.cos() * spread,
            ground + lobe_height * size,
            z + angle.sin() * spread,
        ];
        let radii = [
            size * (0.34 + (lobe * 13 % 4) as f32 * 0.035),
            size * (0.27 + (lobe * 7 % 4) as f32 * 0.025),
            size * (0.32 + (lobe * 19 % 4) as f32 * 0.03),
        ];
        let leaf_tint = 0.88 + (lobe * 23 % 10) as f32 * 0.025;
        append_ellipsoid(
            mesh,
            center,
            radii,
            [0.10 * leaf_tint, 0.25 * leaf_tint, 0.075 * leaf_tint, 1.0],
            kind::ROCK,
        );

        let branch_end = [center[0], center[1] - size * 0.12, center[2]];
        mesh.tube(
            &[
                [x, ground + size * 0.15, z],
                [
                    x + angle.cos() * spread * 0.55,
                    ground + size * 0.38,
                    z + angle.sin() * spread * 0.55,
                ],
                branch_end,
            ],
            &[size * 0.045, size * 0.028, size * 0.012],
            5,
            |_, _| [0.24, 0.16, 0.085, 1.0],
            kind::BARK,
            1.0,
            false,
        );

        let berry_count = 3 + lobe % 2;
        for berry in 0..berry_count {
            let berry_angle = angle + berry as f32 * 2.4 + seed * 0.3;
            let berry_radius = size * (0.23 + (berry * 13 % 5) as f32 * 0.035);
            let fruit = [
                center[0] + berry_angle.cos() * berry_radius,
                center[1] + (berry as f32 * 0.81 - 0.55) * size * 0.18,
                center[2] + berry_angle.sin() * berry_radius,
            ];
            let radius = size * (0.075 + (berry * 7 % 4) as f32 * 0.009);
            append_ellipsoid(
                mesh,
                fruit,
                [radius, radius * 0.92, radius],
                berry_color(fruit_kind),
                kind::ROCK,
            );
            let glint = [
                fruit[0] - berry_angle.sin() * radius * 0.48,
                fruit[1] + radius * 0.45,
                fruit[2] + berry_angle.cos() * radius * 0.48,
            ];
            append_ellipsoid(
                mesh,
                glint,
                [radius * 0.15; 3],
                [0.72, 0.72, 0.63, 1.0],
                kind::ROCK,
            );
        }
    }
}

fn build_berry_bushes(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    for (index, &(patch_x, patch_z, fruit_kind)) in BERRY_PATCHES.iter().enumerate() {
        let seed = index as f32 * 2.71 + 0.83;
        let patch_size = 0.82 + (index * 37 % 100) as f32 / 100.0 * 0.68;
        for plant in 0..3 {
            let angle = seed + plant as f32 * 2.399_963_1;
            let spread = if plant == 0 {
                0.0
            } else {
                1.15 + plant as f32 * 0.48
            };
            let x = patch_x + angle.cos() * spread;
            let z = patch_z + angle.sin() * spread;
            let size = patch_size
                * if plant == 0 {
                    1.0
                } else {
                    0.62 + plant as f32 * 0.08
                };
            append_berry_shrub(
                &mut mesh,
                field,
                x,
                z,
                fruit_kind,
                seed + plant as f32 * 1.37,
                size,
                index + plant,
            );
        }
    }
    mesh
}

fn append_box(mesh: &mut MeshOut, min: V3, max: V3, color: [f32; 4], surface: f32) {
    let faces: [(V3, [V3; 4]); 6] = [
        (
            [0.0, 0.0, -1.0],
            [
                [min[0], min[1], min[2]],
                [max[0], min[1], min[2]],
                [max[0], max[1], min[2]],
                [min[0], max[1], min[2]],
            ],
        ),
        (
            [0.0, 0.0, 1.0],
            [
                [max[0], min[1], max[2]],
                [min[0], min[1], max[2]],
                [min[0], max[1], max[2]],
                [max[0], max[1], max[2]],
            ],
        ),
        (
            [-1.0, 0.0, 0.0],
            [
                [min[0], min[1], max[2]],
                [min[0], min[1], min[2]],
                [min[0], max[1], min[2]],
                [min[0], max[1], max[2]],
            ],
        ),
        (
            [1.0, 0.0, 0.0],
            [
                [max[0], min[1], min[2]],
                [max[0], min[1], max[2]],
                [max[0], max[1], max[2]],
                [max[0], max[1], min[2]],
            ],
        ),
        (
            [0.0, 1.0, 0.0],
            [
                [min[0], max[1], min[2]],
                [max[0], max[1], min[2]],
                [max[0], max[1], max[2]],
                [min[0], max[1], max[2]],
            ],
        ),
        (
            [0.0, -1.0, 0.0],
            [
                [min[0], min[1], max[2]],
                [max[0], min[1], max[2]],
                [max[0], min[1], min[2]],
                [min[0], min[1], min[2]],
            ],
        ),
    ];
    for (normal, corners) in faces {
        let start = mesh.positions.len() as u32;
        for corner in corners {
            vertex(mesh, corner, normal, color, surface);
        }
        mesh.tri(start, start + 1, start + 2);
        mesh.tri(start, start + 2, start + 3);
    }
}

fn build_chests(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    for (index, (x, z)) in CHESTS.into_iter().enumerate() {
        let ground = field.height(x, z) + 0.10;
        let yaw = index as f32 * 0.71;
        let (sin, cos) = yaw.sin_cos();
        let transform_point = |local: V3| {
            [
                x + local[0] * cos + local[2] * sin,
                ground + local[1],
                z - local[0] * sin + local[2] * cos,
            ]
        };
        let mut local = MeshOut::default();
        append_box(
            &mut local,
            [-1.0, 0.0, -0.72],
            [1.0, 0.86, 0.72],
            [0.31, 0.15, 0.055, 1.0],
            kind::BARK,
        );
        append_box(
            &mut local,
            [-1.08, 0.86, -0.78],
            [1.08, 1.18, 0.78],
            [0.38, 0.20, 0.075, 1.0],
            kind::BARK,
        );
        for side in [-1.0, 1.0] {
            append_box(
                &mut local,
                [side * 0.72 - 0.045, 0.04, -0.75],
                [side * 0.72 + 0.045, 1.16, 0.75],
                [0.27, 0.28, 0.26, 1.0],
                ROCK,
            );
        }
        append_box(
            &mut local,
            [-0.20, 0.50, -0.79],
            [0.20, 0.74, -0.75],
            [0.72, 0.52, 0.17, 1.0],
            ROCK,
        );
        let base = mesh.positions.len() as u32;
        for position in &local.positions {
            mesh.positions.push(transform_point(*position));
        }
        mesh.normals.extend(local.normals.iter().map(|normal| {
            [
                normal[0] * cos + normal[2] * sin,
                normal[1],
                -normal[0] * sin + normal[2] * cos,
            ]
        }));
        mesh.colors.extend_from_slice(&local.colors);
        mesh.uvs.extend_from_slice(&local.uvs);
        mesh.uv2.extend_from_slice(&local.uv2);
        mesh.indices
            .extend(local.indices.iter().map(|index| index + base));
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

fn lava_pool_edge_radius(angle: f32) -> f32 {
    108.0 + 2.4 * (angle * 5.0).sin() + 1.4 * (angle * 9.0 + 0.7).cos()
}

fn build_lava(field: &Field) -> MeshOut {
    let mut mesh = MeshOut::default();
    let across = [-5.0f32, -3.4, -1.6, 0.0, 1.6, 3.4, 5.0];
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
            let width = 20.0 + (t * 13.0 + segment as f32).sin() * 2.2;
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
    const SEGMENTS: usize = 96;
    const RINGS: usize = 12;
    let pool_level = lava_flow_height(cx, cz).unwrap_or_else(|| field.height(cx, cz) + 0.8);
    let mut rings = Vec::with_capacity(RINGS);
    for ring in 0..RINGS {
        let fraction = (ring + 1) as f32 / RINGS as f32;
        let mut ids = Vec::with_capacity(SEGMENTS);
        for i in 0..SEGMENTS {
            let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            let shore_radius = lava_pool_edge_radius(angle);
            let radius = shore_radius * fraction;
            let x = cx + angle.cos() * radius;
            let z = cz + angle.sin() * radius;
            let ripple = 0.14 * (angle * 5.0 + fraction * 7.0).sin()
                + 0.07 * (angle * 11.0 - fraction * 3.0).cos();
            let ground = field.height(x, z);
            let y = if ring == RINGS - 1 {
                ground + 0.16
            } else {
                let bank_fill = smoothstep(0.68, 1.0, fraction);
                let conforming_surface = pool_level + (ground + 0.16 - pool_level) * bank_fill;
                (conforming_surface + ripple * smoothstep(0.55, 0.9, fraction)).max(ground + 0.18)
            };
            ids.push(lava_vertex(&mut mesh, [x, y, z]));
        }
        rings.push(ids);
    }
    let center = lava_vertex(
        &mut mesh,
        [cx, pool_level.max(field.height(cx, cz) + 0.35), cz],
    );
    for i in 0..SEGMENTS {
        mesh.tri(center, rings[0][i], rings[0][(i + 1) % SEGMENTS]);
    }
    for pair in rings.windows(2) {
        for i in 0..SEGMENTS {
            let next = (i + 1) % SEGMENTS;
            mesh.tri(pair[0][i], pair[1][i], pair[0][next]);
            mesh.tri(pair[0][next], pair[1][i], pair[1][next]);
        }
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
        build_river(&world.field),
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
    spawn_spray_cluster(
        &mut commands,
        &droplet_mesh,
        &world.water_material,
        center,
        downstream,
        0,
        36,
    );
    for (index, (segment, t)) in [(2usize, 0.48f32), (4, 0.52), (5, 0.24), (6, 0.62)]
        .into_iter()
        .enumerate()
    {
        let (ax, az) = RIVER_POINTS[segment];
        let (bx, bz) = RIVER_POINTS[segment + 1];
        let x = ax + (bx - ax) * t;
        let z = az + (bz - az) * t;
        let level = water_surface_height(x, z).unwrap_or_else(|| terrain_height(x, z));
        let direction = Vec3::new(bx - ax, 0.0, bz - az).normalize_or_zero();
        spawn_spray_cluster(
            &mut commands,
            &droplet_mesh,
            &world.water_material,
            Vec3::new(x, level + 0.12, z),
            direction,
            40 + index * 16,
            24,
        );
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
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.material,
        build_paths(&world.field),
    );
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.material,
        build_chests(&world.field),
    );
    spawn_feature_mesh(
        &mut commands,
        &mut meshes,
        &world.material,
        build_berry_bushes(&world.field),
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
    fn lake_mesh_uses_dedicated_surface_tag_and_shore_coordinates() {
        let lake = build_lake();
        assert!(lake.uv2.iter().all(|uv| uv[0] == LAKE_WATER));
        assert!(lake.uv2.iter().any(|uv| uv[1] < 0.01));
        assert!(lake.uv2.iter().any(|uv| uv[1] > 0.99));
        assert!(lake.triangle_count() >= 9_000);
        for &(x, z) in &[RIVER_POINTS[3], RIVER_POINTS[5]] {
            assert!(
                lake.positions
                    .iter()
                    .any(|position| (position[0] - x).hypot(position[2] - z) < 12.0),
                "lake mesh should cover the river junction at ({x}, {z})"
            );
        }
    }

    #[test]
    fn lake_and_river_meshes_have_expected_geometry() {
        let lake = build_lake();
        let field = Field::build();
        let river = build_river(&field);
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
    fn river_surface_reaches_both_banks_and_carries_flow_coordinates() {
        let field = Field::build();
        let (ax, az) = RIVER_POINTS[5];
        let (bx, bz) = RIVER_POINTS[6];
        let t = 0.22;
        let x = ax + (bx - ax) * t;
        let z = az + (bz - az) * t;
        let length = (bx - ax).hypot(bz - az);
        let normal = [-(bz - az) / length, (bx - ax) / length];
        let level = water_surface_height(x, z).unwrap();
        let left = river_bank_distance(&field, x, z, normal, -1.0, level);
        let right = river_bank_distance(&field, x, z, normal, 1.0, level);
        assert!(
            left >= 20.0 && right >= 20.0,
            "river banks too close: {left}, {right}"
        );
        for (distance, side) in [(left, -1.0), (right, 1.0)] {
            let ground = field.height(
                x + normal[0] * side * distance,
                z + normal[1] * side * distance,
            );
            assert!(
                (level - ground).abs() < 0.8,
                "water edge does not meet bank: {level} vs {ground}"
            );
        }

        let river = build_river(&field);
        let flow_vertices = river
            .uvs
            .iter()
            .filter(|uv| uv[1] < 4.0)
            .collect::<Vec<_>>();
        assert!(flow_vertices.len() > 2_000);
        let max_flow_distance = flow_vertices.iter().map(|uv| uv[0]).fold(0.0f32, f32::max);
        assert!(max_flow_distance > 100.0);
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
        assert!(trees.triangle_count() > 5_000);
        let variant_sizes: Vec<usize> = (0..4)
            .map(|crown| {
                let mut tree = MeshOut::default();
                append_dead_tree(
                    &mut tree,
                    STEPPE_CENTER.0,
                    STEPPE_CENTER.1,
                    field.height(STEPPE_CENTER.0, STEPPE_CENTER.1),
                    12.0,
                    crown as f32 * 0.7,
                    crown,
                );
                tree.positions.len()
            })
            .collect();
        assert!(
            variant_sizes
                .iter()
                .enumerate()
                .all(|(index, size)| variant_sizes[index + 1..].iter().all(|other| other != size)),
            "steppe trees should have four distinct branch/crown silhouettes"
        );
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
                position[1] >= field.height(position[0], position[2]) - 0.6,
                "dead tree branch rooted below/above ground at {position:?}"
            );
        }
    }

    #[test]
    fn three_narrow_paths_stay_on_the_rendered_terrain() {
        let field = Field::build();
        let paths = build_paths(&field);
        assert_eq!(PATHS.len(), 3);
        assert!(paths.triangle_count() > 1_500);
        for position in &paths.positions {
            assert!(
                (position[1] - field.height(position[0], position[2]) - 0.09).abs() < 1e-4,
                "path does not conform to the terrain at {position:?}"
            );
        }
        let left = paths.positions[0];
        let right = paths.positions[2];
        let width = (left[0] - right[0]).hypot(left[2] - right[2]);
        assert!(width <= 3.4, "pathway should remain narrow: {width}m");
        assert!(
            PATHS.iter().all(|route| {
                (0..route.len() - 1).any(|segment| {
                    let midpoint = (
                        (route[segment].0 + route[segment + 1].0) * 0.5,
                        (route[segment].1 + route[segment + 1].1) * 0.5,
                    );
                    let curve = path_curve(route, segment, 0.5);
                    (curve.0 - midpoint.0).hypot(curve.1 - midpoint.1) > 0.2
                })
            }),
            "each trail should have smooth bends rather than straight segments"
        );
        assert!(
            PATHS[1].len() >= 8,
            "volcano trail needs frequent waypoints"
        );
        let volcanic_endpoint = PATHS[1][PATHS[1].len() - 1];
        assert!(
            (volcanic_endpoint.0 - VOLCANO_CENTER.0).hypot(volcanic_endpoint.1 - VOLCANO_CENTER.1)
                > 120.0,
            "volcano trail should reach the crater rim without crossing the lava"
        );
    }

    #[test]
    fn three_chests_are_grounded_and_have_distinct_locations() {
        let field = Field::build();
        let chests = build_chests(&field);
        assert_eq!(CHESTS.len(), 3);
        assert!(chests.triangle_count() >= 100);
        for (x, z) in CHESTS {
            assert!(field.slope(x, z) < 0.5);
            assert!(
                CHESTS
                    .iter()
                    .filter(|&&(cx, cz)| cx == x && cz == z)
                    .count()
                    == 1
            );
        }

        assert!(
            chests
                .positions
                .iter()
                .all(|position| position[1].is_finite())
        );
    }

    #[test]
    fn berry_bushes_have_four_blackberry_patches_and_five_varied_fruit_patches() {
        let field = Field::build();
        let bushes = build_berry_bushes(&field);

        assert_eq!(BERRY_PATCHES.len(), 9);
        assert_eq!(BERRY_PATCHES.iter().filter(|bush| bush.2 == 0).count(), 4);
        assert_eq!(BERRY_PATCHES.iter().filter(|bush| bush.2 != 0).count(), 5);
        assert!(bushes.triangle_count() > 30_000);
        assert!(
            BERRY_PATCHES.iter().all(|&(x, z, _)| {
                field.slope(x, z) < 0.75
                    && water_surface_height(x, z).is_none()
                    && field.density(x, z) < 0.12
            }),
            "berry bushes must have dry, level, accessible clearings"
        );
        assert_eq!(
            BERRY_PATCHES
                .iter()
                .map(|&(_, _, fruit_kind)| fruit_kind)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            6,
            "mixed patches should use five fruit colors plus blackberries"
        );
    }

    #[test]
    fn lava_flow_mesh_tracks_its_carved_channel() {
        let field = Field::build();
        let lava = build_lava(&field);
        assert!(lava.triangle_count() > 500);
        let (ax, az) = LAVA_ROUTE[2];
        let (bx, bz) = LAVA_ROUTE[3];
        let dx = bx - ax;
        let dz = bz - az;
        let length = dx.hypot(dz);
        let widest_cross_section = lava
            .positions
            .iter()
            .filter_map(|position| {
                let t = ((position[0] - ax) * dx + (position[2] - az) * dz) / length.powi(2);
                (0.25..=0.75).contains(&t).then(|| {
                    let nearest_x = ax + dx * t;
                    let nearest_z = az + dz * t;
                    (position[0] - nearest_x).hypot(position[2] - nearest_z)
                })
            })
            .fold(0.0f32, f32::max);
        assert!(
            (17.0..=25.0).contains(&widest_cross_section),
            "lava channel should render about 40-50 m wide, got half-width {widest_cross_section}"
        );
        for position in &lava.positions {
            let clearance = position[1] - field.height(position[0], position[2]);
            assert!(
                (0.1..=180.0).contains(&clearance),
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
                    clearance <= 180.0,
                    "lava centerline is outside the crater/channel fill at {position:?}"
                );
            }
        }
    }

    #[test]
    fn lava_pool_shoreline_meets_the_crater_ground() {
        let field = Field::build();
        let (cx, cz) = VOLCANO_CENTER;
        assert!(lava_flow_height(cx, cz).is_some());
        let lava = build_lava(&field);
        let edge_start = lava.positions.len() - 97;
        let edge_vertices = &lava.positions[edge_start..edge_start + 96];
        for (segment, position) in edge_vertices.iter().enumerate() {
            let radius = (position[0] - cx).hypot(position[2] - cz);
            let ground = field.height(position[0], position[2]);
            assert!(
                (position[1] - ground - 0.16).abs() < 1e-4,
                "lava shoreline does not sit on the crater edge at segment {segment}"
            );
            assert!((104.0..=112.0).contains(&radius));
        }
    }
}
