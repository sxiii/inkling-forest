//! Player camera: position/yaw/pitch, run (gravity + jump) / fly modes.
//! Ported from v1 — same constants, same behavior. Pure logic; the Bevy system
//! reads the result and writes the camera Transform.

use bevy::ecs::resource::Resource;

use crate::world::terrain_height;

#[derive(Clone, Debug, Resource)]
pub struct CameraRig {
    pub pos: [f32; 3],
    pub yaw: f32,   // radians; 0 = looking toward -Z (north)
    pub pitch: f32, // radians; + = looking up, clamped
    pub velocity: [f32; 3],
    pub on_ground: bool,
    pub fly: bool,
    pub fov_y: f32,
}

#[derive(Default, Clone, Debug)]
pub struct InputState {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub jump: bool,
    pub sprint: bool,
}

#[inline]
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn len(a: [f32; 3]) -> f32 {
    (dot(a, a)).sqrt()
}

impl CameraRig {
    pub const WALK_SPEED: f32 = 10.0;
    pub const SPRINT_MULT: f32 = 2.2;
    pub const FLY_SPEED: f32 = 55.0;
    pub const GRAVITY: f32 = -28.0;
    pub const JUMP_SPEED: f32 = 24.0;
    pub const EYE_HEIGHT: f32 = 1.7;
    pub const ACCEL: f32 = 30.0;
    pub const FOV_Y: f32 = 1.05;
    pub const MAX_Y: f32 = 400.0;

    pub fn new(pos: [f32; 3]) -> CameraRig {
        CameraRig {
            pos,
            yaw: 0.42,
            pitch: -0.05,
            velocity: [0.0, 0.0, 0.0],
            on_ground: false,
            fly: false,
            fov_y: Self::FOV_Y,
        }
    }

    /// Camera forward direction (normalized).
    pub fn forward(&self) -> [f32; 3] {
        let cy = self.yaw.cos();
        let sy = self.yaw.sin();
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        let f = [-sy * cp, sp, -cy * cp];
        let l = len(f).max(1e-6);
        [f[0] / l, f[1] / l, f[2] / l]
    }

    /// Horizontal right vector (perpendicular to forward, on the ground plane).
    pub fn view_right(&self) -> [f32; 3] {
        let f = self.forward();
        let fh = [f[0], 0.0, f[2]];
        let fh_len = len(fh).max(1e-6);
        [-fh[2] / fh_len, 0.0, fh[0] / fh_len]
    }

    pub fn update(&mut self, dt: f32, input: &InputState) {
        let f = self.forward();
        let r = self.view_right();
        let f_h = [f[0], 0.0, f[2]];
        let f_hn = len(f_h).max(1e-6);
        // Walking stays level, while flight follows the camera's full look
        // direction so looking up/down lets W/S move through 3D space.
        let fwd_dir = if self.fly {
            f
        } else {
            [f_h[0] / f_hn, 0.0, f_h[2] / f_hn]
        };

        let mut wish = [0.0f32; 3];
        if input.forward {
            wish[0] += fwd_dir[0];
            wish[1] += fwd_dir[1];
            wish[2] += fwd_dir[2];
        }
        if input.back {
            wish[0] -= fwd_dir[0];
            wish[2] -= fwd_dir[2];
        }
        if input.left {
            wish[0] -= r[0];
            wish[2] -= r[2];
        }
        if input.right {
            wish[0] += r[0];
            wish[2] += r[2];
        }

        if self.fly {
            if input.up {
                wish[1] += 1.0;
            }
            if input.down {
                wish[1] -= 1.0;
            }
            let speed = Self::FLY_SPEED * (if input.sprint { 1.7 } else { 1.0 });
            let w = len(wish);
            self.velocity = if w > 1e-4 {
                [
                    wish[0] / w * speed,
                    wish[1] / w * speed,
                    wish[2] / w * speed,
                ]
            } else {
                [0.0, 0.0, 0.0]
            };
        } else {
            let speed = Self::WALK_SPEED * (if input.sprint { Self::SPRINT_MULT } else { 1.0 });
            let w = len(wish);
            let target = if w > 1e-4 {
                [wish[0] / w * speed, 0.0, wish[2] / w * speed]
            } else {
                [0.0, 0.0, 0.0]
            };
            let k = (Self::ACCEL * dt).min(1.0);
            self.velocity[0] += (target[0] - self.velocity[0]) * k;
            self.velocity[2] += (target[2] - self.velocity[2]) * k;
            // gravity
            self.velocity[1] += Self::GRAVITY * dt;
        }

        self.pos[0] += self.velocity[0] * dt;
        self.pos[1] += self.velocity[1] * dt;
        self.pos[2] += self.velocity[2] * dt;

        // ground collision
        let ground = terrain_height(self.pos[0], self.pos[2]) + Self::EYE_HEIGHT;
        if self.pos[1] <= ground {
            self.pos[1] = ground;
            if self.velocity[1] < 0.0 {
                self.velocity[1] = 0.0;
            }
            self.on_ground = true;
            if input.jump && !self.fly {
                self.velocity[1] = Self::JUMP_SPEED;
                self.on_ground = false;
            }
        } else {
            self.on_ground = false;
        }

        // keep out of the sky / world edge
        self.pos[0] = self.pos[0].clamp(0.5, 4095.5);
        self.pos[1] = self.pos[1].clamp(0.5, Self::MAX_Y);
        self.pos[2] = self.pos[2].clamp(0.5, 4095.5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_reaches_a_substantially_higher_apex_than_walk_height() {
        let x = 2048.0;
        let z = 2048.0;
        let ground = terrain_height(x, z);
        let mut rig = CameraRig::new([x, ground + CameraRig::EYE_HEIGHT, z]);
        let mut input = InputState {
            jump: true,
            ..InputState::default()
        };
        rig.update(1.0 / 120.0, &input);
        input.jump = false;
        let mut apex = rig.pos[1];
        for _ in 0..480 {
            rig.update(1.0 / 120.0, &input);
            apex = apex.max(rig.pos[1]);
        }
        assert!(
            apex - ground - CameraRig::EYE_HEIGHT > 9.0,
            "jump apex was only {}m above the ground",
            apex - ground - CameraRig::EYE_HEIGHT
        );
    }
}
