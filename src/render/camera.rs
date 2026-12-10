//! Camera: spawn (3D + 2D HUD camera), input sync, mouse look, per-frame
//! camera update and Transform write.

use bevy::camera::{
    Camera, Camera2d, Camera3d, ClearColorConfig, Exposure, Hdr, PerspectiveProjection, Projection,
    visibility::RenderLayers,
};
use bevy::input::mouse::{AccumulatedMouseMotion, MouseButton};
use bevy::pbr::{
    AtmosphereSettings, ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel,
};
use bevy::prelude::*;
use bevy::render::view::{Msaa, Tonemapping};
use bevy::ui::IsDefaultUiCamera;
use bevy::window::{CursorGrabMode, CursorOptions, MonitorSelection, PrimaryWindow, WindowMode};

use crate::camera::{CameraRig, InputState};
use crate::render::wind::Wind;
use crate::world::terrain_height;

/// Spawn parameters from the CLI (--view / defaults).
#[derive(Resource)]
pub struct SpawnParams {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
    /// Explicit height; when None the camera sits (eye height) above the terrain.
    pub height: Option<f32>,
}

impl SpawnParams {
    pub const DEFAULT_X: f32 = 2048.0;
    pub const DEFAULT_Z: f32 = 2950.0;
    pub const DEFAULT_YAW: f32 = 0.42;
    pub const DEFAULT_PITCH: f32 = -0.05;

    pub const EYE_HEIGHT: f32 = CameraRig::EYE_HEIGHT;

    pub fn spawn_position(&self) -> [f32; 3] {
        let y = self
            .height
            .unwrap_or_else(|| terrain_height(self.x, self.z) + Self::EYE_HEIGHT);
        [self.x, y, self.z]
    }
}

/// Tracks the pointer grab state (true while we hold the cursor).
/// Inserted by `main.rs` only in non-screenshot mode.
#[derive(Resource)]
pub struct CursorGrabbed {
    pub grabbed: bool,
}

/// One-shot Space keypress flag.
#[derive(Resource, Default)]
pub struct JumpRequested {
    pub requested: bool,
}

/// Startup: insert the rig resource and spawn the camera entities.
pub fn spawn_camera(
    mut commands: Commands,
    mut params: ResMut<SpawnParams>,
    forest_spawn: Option<Res<crate::render::world::ForestSpawn>>,
) {
    if let Some(fs) = forest_spawn
        && params.x == SpawnParams::DEFAULT_X
        && params.z == SpawnParams::DEFAULT_Z
        && params.height.is_none()
    {
        params.x = fs.0;
        params.z = fs.1;
    }
    let pos = params.spawn_position();
    let mut rig = CameraRig::new([pos[0], pos[1], pos[2]]);
    rig.yaw = params.yaw;
    rig.pitch = params.pitch;

    let fov = rig.fov_y;

    commands.insert_resource(rig);
    commands.insert_resource(JumpRequested::default());

    let cam = commands
        .spawn((
            Camera3d::default(),
            Projection::Perspective(PerspectiveProjection {
                fov,
                near: 1.0,
                far: 4500.0,
                ..default()
            }),
            AtmosphereSettings::default(),
            Hdr,
            Exposure { ev100: 9.7 },
            Tonemapping::TonyMcMapface,
            Msaa::Off,
            Transform::from_translation(Vec3::new(pos[0], pos[1], pos[2])),
        ))
        .id();
    if crate::render::quality::flag("INKLING_SSAO") {
        let quality_level = match crate::render::quality::value("INKLING_SSAO_QUALITY", 1) {
            0 => ScreenSpaceAmbientOcclusionQualityLevel::Low,
            1 => ScreenSpaceAmbientOcclusionQualityLevel::Medium,
            2 => ScreenSpaceAmbientOcclusionQualityLevel::High,
            _ => ScreenSpaceAmbientOcclusionQualityLevel::Ultra,
        };
        commands.entity(cam).insert(ScreenSpaceAmbientOcclusion {
            quality_level,
            ..default()
        });
    }

    // UI camera for the HUD. Higher order so it draws on top of the 3D scene;
    // the main texture is cleared to fully transparent black each frame so
    // the scene shows through the transparent background of the HUD sprite.
    // It only sees layer 1, which the HUD sprite is alone on (the 3D camera
    // keeps layer 0).
    let ui_layers = RenderLayers::layer(1);
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::Custom(Color::srgba(0.0, 0.0, 0.0, 0.0)),
            ..default()
        },
        ui_layers.clone(),
        IsDefaultUiCamera,
    ));
}

/// Write the camera Transform from the rig (once per frame).
pub fn update_camera(rig: Res<CameraRig>, mut query: Query<&mut Transform, With<Camera3d>>) {
    let f = rig.forward();
    let pos = Vec3::new(rig.pos[0], rig.pos[1], rig.pos[2]);
    let forward_target = pos + Vec3::new(f[0], f[1], f[2]);

    for mut t in &mut query {
        *t = Transform::from_translation(pos).looking_at(forward_target, Vec3::Y);
    }
}

/// Per-frame input sync + camera update. Skipped entirely in screenshot mode
/// (systems are added conditionally from main.rs).
pub fn input_and_update(
    time: Res<Time>,
    mut rig: ResMut<CameraRig>,
    input: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut jump: ResMut<JumpRequested>,
    mut wind: ResMut<Wind>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut grabbed: ResMut<CursorGrabbed>,
    mut window_cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    // ---- held-key movement state ----
    let mut state = InputState {
        forward: input.pressed(KeyCode::KeyW) || input.pressed(KeyCode::ArrowUp),
        back: input.pressed(KeyCode::KeyS) || input.pressed(KeyCode::ArrowDown),
        left: input.pressed(KeyCode::KeyA) || input.pressed(KeyCode::ArrowLeft),
        right: input.pressed(KeyCode::KeyD) || input.pressed(KeyCode::ArrowRight),
        up: input.pressed(KeyCode::KeyE),
        down: input.pressed(KeyCode::KeyR),
        sprint: input.pressed(KeyCode::ShiftLeft) || input.pressed(KeyCode::ShiftRight),
        ..default()
    };

    // ---- one-shot keys ----
    if input.just_pressed(KeyCode::Space) {
        jump.requested = true;
    }
    if input.just_pressed(KeyCode::KeyV) {
        rig.fly = !rig.fly;
    }
    if input.just_pressed(KeyCode::KeyT) {
        wind.toggle();
    }
    if input.just_pressed(KeyCode::Escape) {
        grabbed.grabbed = false;
        for mut cursor in &mut window_cursor {
            cursor.grab_mode = CursorGrabMode::None;
        }
    }
    // Click to (re)capture the mouse after the cursor was released.
    if mouse.just_pressed(MouseButton::Left) && !grabbed.grabbed {
        grabbed.grabbed = true;
        for mut cursor in &mut window_cursor {
            cursor.grab_mode = CursorGrabMode::Locked;
        }
    }
    if input.just_pressed(KeyCode::F11) {
        for mut window in &mut windows {
            window.mode = match window.mode {
                WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
                _ => WindowMode::Windowed,
            };
        }
    }

    let dt = time.delta_secs().min(0.05);
    state.jump = jump.requested;
    jump.requested = false;

    rig.update(dt, &state);
}

/// Mouse-look system: yaw/pitch from the window's accumulated motion.
pub fn mouse_look(
    accumulated: Res<AccumulatedMouseMotion>,
    grabbed: Res<CursorGrabbed>,
    mut rig: ResMut<CameraRig>,
) {
    if !grabbed.grabbed {
        return;
    }
    let delta = accumulated.delta;
    rig.yaw -= delta.x * 0.0022;
    rig.pitch -= delta.y * 0.0022;
    rig.pitch = rig.pitch.clamp(-1.45, 1.45);
}
