//! Repeatable camera route for screenshots, profiling and cinematic movement.

use bevy::prelude::*;
use std::sync::OnceLock;

use crate::camera::CameraRig;
use crate::world::heightmap::{
    LAKE, RIVER_POINTS, SNOW_FOREST_CENTER, STEPPE_CENTER, VOLCANO_CENTER, terrain_height,
    waterfall_location,
};

#[derive(Clone, Copy)]
struct Waypoint {
    x: f32,
    z: f32,
    agl: f32,
    speed: f32,
}

fn build_waypoints() -> [Waypoint; 10] {
    let (fall_x, fall_z) = waterfall_location();
    [
        Waypoint {
            x: 1780.0,
            z: 2780.0,
            agl: 34.0,
            speed: 58.0,
        },
        Waypoint {
            x: RIVER_POINTS[2].0,
            z: RIVER_POINTS[2].1,
            agl: 24.0,
            speed: 34.0,
        },
        Waypoint {
            x: fall_x,
            z: fall_z,
            agl: 22.0,
            speed: 30.0,
        },
        Waypoint {
            x: SNOW_FOREST_CENTER.0,
            z: SNOW_FOREST_CENTER.1,
            agl: 68.0,
            speed: 48.0,
        },
        Waypoint {
            x: 1420.0,
            z: 1730.0,
            agl: 145.0,
            speed: 132.0,
        },
        Waypoint {
            x: LAKE.0,
            z: LAKE.1,
            agl: 28.0,
            speed: 38.0,
        },
        Waypoint {
            x: 2780.0,
            z: 2440.0,
            agl: 104.0,
            speed: 148.0,
        },
        Waypoint {
            x: STEPPE_CENTER.0,
            z: STEPPE_CENTER.1,
            agl: 43.0,
            speed: 48.0,
        },
        Waypoint {
            x: VOLCANO_CENTER.0,
            z: VOLCANO_CENTER.1,
            agl: 74.0,
            speed: 42.0,
        },
        Waypoint {
            x: 1850.0,
            z: 3260.0,
            agl: 185.0,
            speed: 165.0,
        },
    ]
}

fn route_data() -> &'static ([Waypoint; 10], [f32; 10], f32) {
    static ROUTE: OnceLock<([Waypoint; 10], [f32; 10], f32)> = OnceLock::new();
    ROUTE.get_or_init(|| {
        let waypoints = build_waypoints();
        let travel_times = std::array::from_fn(|index| {
            let from = waypoints[index];
            let to = waypoints[(index + 1) % waypoints.len()];
            (to.x - from.x).hypot(to.z - from.z) / from.speed.max(1.0)
        });
        let total_travel_time = travel_times.iter().sum();
        (waypoints, travel_times, total_travel_time)
    })
}

#[derive(Resource)]
pub struct Flythrough {
    elapsed: f32,
    duration: f32,
    pub enabled: bool,
}

impl Flythrough {
    pub fn new(duration: f32, enabled: bool) -> Self {
        Self {
            elapsed: 0.0,
            duration: duration.max(1.0),
            enabled,
        }
    }

    fn position(&self, elapsed: f32) -> ([f32; 3], f32) {
        let (waypoints, travel_times, total_travel_time) = route_data();
        let mut route_time = elapsed.rem_euclid(self.duration) / self.duration * total_travel_time;
        let mut segment = 0;
        while route_time >= travel_times[segment] {
            route_time -= travel_times[segment];
            segment += 1;
            if segment == waypoints.len() {
                segment = 0;
            }
        }
        let from = waypoints[segment];
        let to = waypoints[(segment + 1) % waypoints.len()];
        let blend = smoothstep(route_time / travel_times[segment].max(1e-4));
        let x = lerp(from.x, to.x, blend);
        let z = lerp(from.z, to.z, blend);
        let agl = lerp(from.agl, to.agl, blend);
        let dx = to.x - from.x;
        let dz = to.z - from.z;
        let yaw = (-dx).atan2(-dz);
        ([x, terrain_height(x, z) + agl, z], yaw)
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

pub fn update_flythrough(
    time: Res<Time>,
    input: Res<ButtonInput<KeyCode>>,
    mut flythrough: ResMut<Flythrough>,
    mut rig: ResMut<CameraRig>,
) {
    if input.just_pressed(KeyCode::KeyF) {
        flythrough.enabled = !flythrough.enabled;
        if flythrough.enabled {
            flythrough.elapsed = 0.0;
        }
    }
    if !flythrough.enabled {
        return;
    }

    flythrough.elapsed += time.delta_secs();
    let (position, yaw) = flythrough.position(flythrough.elapsed);
    rig.pos = position;
    rig.yaw = yaw;
    rig.pitch = -0.28;
    rig.velocity = [0.0; 3];
    rig.fly = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_stays_in_world_and_varies_height_for_five_minutes() {
        let route = Flythrough::new(300.0, true);
        let mut min_height = f32::MAX;
        let mut max_height = f32::MIN;
        let mut min_speed = f32::MAX;
        let mut max_speed = f32::MIN;
        let mut previous = route.position(0.0).0;

        for frame in 0..18_000 {
            let elapsed = frame as f32 / 60.0;
            let (position, _) = route.position(elapsed);
            assert!((0.0..=4096.0).contains(&position[0]));
            assert!((0.0..=400.0).contains(&position[1]));
            assert!((0.0..=4096.0).contains(&position[2]));
            let agl = position[1] - terrain_height(position[0], position[2]);
            min_height = min_height.min(agl);
            max_height = max_height.max(agl);
            let speed = (position[0] - previous[0]).hypot(position[2] - previous[2]) * 60.0;
            if speed > 0.01 {
                min_speed = min_speed.min(speed);
                max_speed = max_speed.max(speed);
            }
            previous = position;
        }

        assert!(max_height - min_height > 140.0);
        assert!(max_speed - min_speed > 50.0);

        let (fall_x, fall_z) = waterfall_location();
        let targets = [
            SNOW_FOREST_CENTER,
            STEPPE_CENTER,
            VOLCANO_CENTER,
            (LAKE.0, LAKE.1),
            (fall_x, fall_z),
            RIVER_POINTS[2],
            (1780.0, 2780.0),
            (2780.0, 2440.0),
        ];
        for (target_x, target_z) in targets {
            let closest = (0..18_000)
                .map(|frame| {
                    let position = route.position(frame as f32 / 60.0).0;
                    (position[0] - target_x).hypot(position[2] - target_z)
                })
                .fold(f32::INFINITY, f32::min);
            assert!(
                closest < 20.0,
                "flythrough misses required region at ({target_x}, {target_z}) by {closest}m"
            );
        }
    }
}
