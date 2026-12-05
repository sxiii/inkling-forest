//! Wind: toggle state + slight tree sway.
//!
//! The toggle is flipped with the `T` key (see `input_and_update`). While wind
//! is on, every streamed full/mid tree entity sways around its base with a
//! small, slowly-varying tilt (whole-tree flex). When the toggle is off the
//! sway strength ramps back to zero, so trees settle upright without a pop.

use bevy::prelude::*;

/// Global wind state (resource). `strength` eases toward `on ? 1 : 0` each
/// frame so enabling/disabling never snaps the trees.
#[derive(Resource)]
pub struct Wind {
    pub on: bool,
    /// Accumulated sway clock in seconds (frozen while fully settled).
    pub time: f32,
    /// Current sway strength in [0, 1].
    pub strength: f32,
}

impl Default for Wind {
    fn default() -> Self {
        Self {
            on: true,
            time: 0.0,
            strength: 1.0,
        }
    }
}

impl Wind {
    pub fn toggle(&mut self) {
        self.on = !self.on;
    }
}

/// Per-tree sway parameters, seeded deterministically from the tree's world
/// position so every tree has its own phase / rhythm across sessions.
#[derive(Component, Clone)]
pub struct SwayTree {
    pub phase: f32,
    pub speed: f32,
    pub base_yaw: f32,
    pub tilt: f32,
}

impl SwayTree {
    pub fn from_tree(x: f32, z: f32, yaw: f32, scale: f32) -> Self {
        let h = (x * 127.1 + z * 311.7 + 0.12345).sin() * 43758.5453;
        let phase = (h - h.floor()) * std::f32::consts::TAU;
        let h2 = (x * 269.5 + z * 183.3).sin() * 28001.8384;
        let speed = 0.85 + (h2 - h2.floor()) * 1.15;
        // bigger trees move a little more, but not much — keep it subtle
        let tilt = 0.030 * (0.65 + 0.5 * scale.clamp(0.0, 1.2));
        Self {
            phase,
            speed,
            base_yaw: yaw,
            tilt,
        }
    }
}

/// Per-frame sway. Runs even when wind is off but settles to a no-op once the
/// strength is tiny (early return), so steady-state cost is zero.
pub fn wind_sway(
    time: Res<Time>,
    mut wind: ResMut<Wind>,
    mut query: Query<(&SwayTree, &mut Transform)>,
) {
    if !wind.on && wind.strength < 0.01 {
        wind.strength = 0.0;
        return;
    }
    let dt = time.delta_secs().min(0.05);
    wind.time += dt;
    let target = if wind.on { 1.0 } else { 0.0 };
    // ~2.2 Hz exponential ease toward the target strength
    wind.strength += (target - wind.strength) * (1.0 - (-dt * 2.2).exp());
    let s = wind.strength;
    if s < 0.005 {
        return;
    }
    for (t, mut transform) in &mut query {
        let a = s * t.tilt * (wind.time * t.speed + t.phase).sin();
        let b = s * t.tilt * 0.6 * (wind.time * t.speed * 1.33 + t.phase * 1.7).cos();
        let yaw_q = Quat::from_rotation_y(t.base_yaw);
        let tilt_q = Quat::from_rotation_x(a) * Quat::from_rotation_z(b);
        transform.rotation = yaw_q * tilt_q;
    }
}
