//! Repeatable camera route for screenshots, profiling and cinematic movement.

use bevy::prelude::*;

use crate::camera::CameraRig;
use crate::world::terrain_height;

const WAYPOINTS: [(f32, f32, f32); 8] = [
    (1780.0, 2480.0, 35.0),
    (2050.0, 2180.0, 110.0),
    (2500.0, 2200.0, 55.0),
    (2860.0, 2500.0, 180.0),
    (3000.0, 2920.0, 70.0),
    (2680.0, 3300.0, 135.0),
    (2200.0, 3370.0, 45.0),
    (1840.0, 3050.0, 90.0),
];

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
        let progress = elapsed.rem_euclid(self.duration) / self.duration;
        let route_position = progress * WAYPOINTS.len() as f32;
        let segment = route_position.floor() as usize;
        let blend = smoothstep(route_position.fract());
        let from = WAYPOINTS[segment % WAYPOINTS.len()];
        let to = WAYPOINTS[(segment + 1) % WAYPOINTS.len()];
        let x = lerp(from.0, to.0, blend);
        let z = lerp(from.1, to.1, blend);
        let agl = lerp(from.2, to.2, blend);
        let dx = to.0 - from.0;
        let dz = to.1 - from.1;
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

        for frame in 0..18_000 {
            let (position, _) = route.position(frame as f32 / 60.0);
            assert!((0.0..=4096.0).contains(&position[0]));
            assert!((0.0..=400.0).contains(&position[1]));
            assert!((0.0..=4096.0).contains(&position[2]));
            min_height = min_height.min(position[1]);
            max_height = max_height.max(position[1]);
        }

        assert!(max_height - min_height > 100.0);
    }
}
