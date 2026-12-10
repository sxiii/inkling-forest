//! A five-minute day/night cycle with smooth manual transitions and local weather.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{DirectionalLight, NotShadowCaster};
use bevy::mesh::{Indices, Mesh, Mesh3d, PrimitiveTopology};
use bevy::prelude::*;

use crate::camera::CameraRig;
use crate::render::material::ForestMaterial;
use crate::render::world::WorldAssets;

const DAY_LENGTH_SECONDS: f32 = 300.0;
const MANUAL_TRANSITION_SECONDS: f32 = 12.0;
const WEATHER_PARTICLES: usize = 240;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Weather {
    Clear,
    Rain,
    Snow,
}

#[derive(Resource)]
pub struct DayCycle {
    elapsed: f32,
    day: u32,
    phase_offset: f32,
    transition_from: f32,
    transition_to: f32,
    transition_elapsed: f32,
}

impl Default for DayCycle {
    fn default() -> Self {
        Self {
            elapsed: 0.0,
            day: 1,
            phase_offset: 0.0,
            transition_from: 0.0,
            transition_to: 0.0,
            transition_elapsed: MANUAL_TRANSITION_SECONDS,
        }
    }
}

impl DayCycle {
    fn base_phase(&self) -> f32 {
        (self.elapsed / DAY_LENGTH_SECONDS).fract()
    }

    fn offset(&self) -> f32 {
        let t = smoothstep((self.transition_elapsed / MANUAL_TRANSITION_SECONDS).clamp(0.0, 1.0));
        lerp(self.transition_from, self.transition_to, t)
    }

    fn phase(&self) -> f32 {
        (self.base_phase() + self.offset()).rem_euclid(1.0)
    }

    fn weather(&self) -> Weather {
        match self.day {
            1 => Weather::Clear,
            2 => Weather::Rain,
            _ => Weather::Snow,
        }
    }

    fn advance(&mut self, dt: f32) {
        self.elapsed += dt.max(0.0);
        self.day = (self.elapsed / DAY_LENGTH_SECONDS).floor() as u32 + 1;
        self.transition_elapsed =
            (self.transition_elapsed + dt.max(0.0)).min(MANUAL_TRANSITION_SECONDS);
        self.phase_offset = self.offset();
        if self.transition_elapsed >= MANUAL_TRANSITION_SECONDS {
            self.transition_from = self.phase_offset;
            self.transition_to = self.phase_offset;
        }
    }

    fn toggle_day_night(&mut self) {
        let current = self.offset();
        self.transition_from = current;
        self.transition_to = (current + 0.5).rem_euclid(1.0);
        self.transition_elapsed = 0.0;
    }
}

#[derive(Component)]
pub struct WeatherMesh {
    handle: Handle<Mesh>,
    weather: Weather,
}

type SunLightQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut DirectionalLight, &'static mut Transform),
    (With<DirectionalLight>, Without<WeatherMesh>),
>;

type WeatherQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Transform,
        &'static mut Visibility,
        &'static WeatherMesh,
    ),
    Without<DirectionalLight>,
>;

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn hash01(seed: f32) -> f32 {
    (seed.sin() * 43_758.547).fract().abs()
}

fn empty_weather_mesh() -> Mesh {
    let mut positions = Vec::with_capacity(WEATHER_PARTICLES * 4);
    let mut normals = Vec::with_capacity(WEATHER_PARTICLES * 4);
    let mut uvs = Vec::with_capacity(WEATHER_PARTICLES * 4);
    let mut indices = Vec::with_capacity(WEATHER_PARTICLES * 6);
    for particle in 0..WEATHER_PARTICLES {
        let base = (particle * 4) as u32;
        for corner in [
            [-0.1, 0.0, 0.0],
            [0.1, 0.0, 0.0],
            [0.1, 1.0, 0.0],
            [-0.1, 1.0, 0.0],
        ] {
            positions.push(corner);
            normals.push([0.0, 0.0, 1.0]);
        }
        uvs.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

pub fn spawn_weather(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let rain = meshes.add(empty_weather_mesh());
    let snow = meshes.add(empty_weather_mesh());
    let rain_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.56, 0.72, 0.82, 0.40),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        ..default()
    });
    let snow_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.92, 0.96, 1.0, 0.92),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Mesh3d(rain.clone()),
        MeshMaterial3d(rain_material.clone()),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
        NoFrustumCulling,
        WeatherMesh {
            handle: rain,
            weather: Weather::Rain,
        },
    ));
    commands.spawn((
        Mesh3d(snow.clone()),
        MeshMaterial3d(snow_material.clone()),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
        NoFrustumCulling,
        WeatherMesh {
            handle: snow,
            weather: Weather::Snow,
        },
    ));
}

fn update_weather_mesh(mesh: &mut Mesh, weather: Weather, elapsed: f32) {
    let mut positions = Vec::with_capacity(WEATHER_PARTICLES * 4);
    for particle in 0..WEATHER_PARTICLES {
        let seed = particle as f32 + 1.0;
        let x = hash01(seed * 19.17) * 84.0 - 42.0;
        let z = hash01(seed * 31.71) * 84.0 - 42.0;
        let initial_y = hash01(seed * 11.31) * 55.0;
        match weather {
            Weather::Rain => {
                let speed = 42.0 + hash01(seed * 5.19) * 18.0;
                let y = (initial_y - elapsed * speed).rem_euclid(58.0) - 25.0;
                let wind = 0.18 + hash01(seed * 3.9) * 0.18;
                let width = 0.025 + hash01(seed * 7.7) * 0.025;
                let length = 0.75 + hash01(seed * 9.1) * 0.85;
                positions.extend_from_slice(&[
                    [x, y, z],
                    [x + width, y, z],
                    [x + wind, y + length, z],
                    [x + wind - width, y + length, z],
                ]);
            }
            Weather::Snow => {
                let speed = 2.2 + hash01(seed * 5.19) * 2.5;
                let y = (initial_y - elapsed * speed).rem_euclid(58.0) - 25.0;
                let drift = (elapsed * 0.42 + seed).sin() * 0.8;
                let radius = 0.045 + hash01(seed * 7.7) * 0.075;
                positions.extend_from_slice(&[
                    [x + drift - radius, y, z],
                    [x + drift, y - radius, z],
                    [x + drift + radius, y, z],
                    [x + drift, y + radius, z],
                ]);
            }
            Weather::Clear => unreachable!(),
        }
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
}

pub fn update_day_cycle(
    time: Res<Time>,
    input: Res<ButtonInput<KeyCode>>,
    mut cycle: ResMut<DayCycle>,
    world: Res<WorldAssets>,
    mut materials: ResMut<Assets<ForestMaterial>>,
    mut lights: SunLightQuery,
    mut weather_meshes: WeatherQuery,
    mut meshes: ResMut<Assets<Mesh>>,
    rig: Res<CameraRig>,
) {
    if input.just_pressed(KeyCode::KeyN) {
        cycle.toggle_day_night();
    }
    cycle.advance(time.delta_secs());
    let phase = cycle.phase();
    let angle = phase * std::f32::consts::TAU;
    let elevation = angle.sin();
    let daylight = smoothstep(((elevation + 0.13) / 0.34).clamp(0.0, 1.0));
    let horizon = 1.0 - smoothstep((elevation.abs() / 0.42).clamp(0.0, 1.0));
    let warm = horizon * (0.88 - daylight * 0.12);
    let azimuth = angle - std::f32::consts::FRAC_PI_2;
    let sun_direction = Vec3::new(
        azimuth.cos() * elevation.cos(),
        elevation,
        azimuth.sin() * elevation.cos(),
    )
    .normalize_or_zero();
    let noon_color = Vec3::new(1.0, 0.91, 0.73);
    let sunset_color = Vec3::new(1.0, 0.34, 0.12);
    let sun_color = noon_color.lerp(sunset_color, warm);
    let sun_intensity = lerp(0.035, 1.7, daylight);
    let ambient_day = Vec3::new(0.30, 0.36, 0.46);
    let ambient_night = Vec3::new(0.018, 0.028, 0.085);
    let ambient_dusk = Vec3::new(0.32, 0.13, 0.16);
    let ambient = ambient_night
        .lerp(ambient_day, daylight)
        .lerp(ambient_dusk, warm * 0.55);
    let fog_day = Vec3::new(0.62, 0.70, 0.80);
    let fog_night = Vec3::new(0.018, 0.026, 0.075);
    let fog_dusk = Vec3::new(0.78, 0.30, 0.19);
    let fog = fog_night
        .lerp(fog_day, daylight)
        .lerp(fog_dusk, warm * 0.86);
    let fog_range = Vec4::new(30.0, 0.0, lerp(0.00055, 0.00035, daylight), 0.92);

    for handle in [&world.material, &world.water_material] {
        if let Some(mut material) = materials.get_mut(handle) {
            material.sun_direction = sun_direction.extend(sun_intensity);
            material.sun_color = sun_color.extend(1.0);
            material.ambient = ambient.extend(1.0);
            material.fog_color = fog.extend(1.0);
            material.fog_range = fog_range;
        }
    }
    let light_color = Color::srgb(sun_color.x, sun_color.y, sun_color.z);
    for (mut light, mut transform) in &mut lights {
        light.color = light_color;
        light.illuminance = lerp(100.0, 100_000.0, daylight);
        *transform = Transform::default().looking_to(-sun_direction, Vec3::Y);
    }

    let weather = cycle.weather();
    for (mut transform, mut visibility, weather_mesh) in &mut weather_meshes {
        let active = weather_mesh.weather == weather;
        *visibility = if active {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        transform.translation = Vec3::from_array(rig.pos);
        if active && let Some(mut mesh) = meshes.get_mut(&weather_mesh.handle) {
            update_weather_mesh(&mut mesh, weather, cycle.elapsed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_weather_changes_after_five_minutes_then_to_snow() {
        let mut cycle = DayCycle::default();
        assert_eq!(cycle.weather(), Weather::Clear);
        cycle.advance(DAY_LENGTH_SECONDS);
        assert_eq!(cycle.day, 2);
        assert_eq!(cycle.weather(), Weather::Rain);
        cycle.advance(DAY_LENGTH_SECONDS);
        assert_eq!(cycle.day, 3);
        assert_eq!(cycle.weather(), Weather::Snow);
    }

    #[test]
    fn manual_toggle_transitions_by_half_a_day_without_a_phase_jump() {
        let mut cycle = DayCycle::default();
        let before = cycle.phase();
        cycle.toggle_day_night();
        assert!((cycle.phase() - before).abs() < 1e-5);
        cycle.advance(MANUAL_TRANSITION_SECONDS);
        let expected =
            (before + 0.5 + MANUAL_TRANSITION_SECONDS / DAY_LENGTH_SECONDS).rem_euclid(1.0);
        assert!((cycle.phase() - expected).abs() < 1e-5);
    }

    #[test]
    fn precipitation_mesh_has_batched_quad_topology() {
        let rain = empty_weather_mesh();
        let snow = empty_weather_mesh();
        assert_eq!(rain.count_vertices(), WEATHER_PARTICLES * 4);
        assert_eq!(snow.count_vertices(), WEATHER_PARTICLES * 4);
    }
}
