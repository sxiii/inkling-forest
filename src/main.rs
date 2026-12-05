//! Inkling Forest: Rust + Bevy rendering of a large realistic forest.
//!
//! Runs a big terrain, forest LOD chain (near / mid / far) and a little game.
//! CLI:
//!   --screenshot <path>   capture the primary window after N frames
//!   --frames <n>          hold-frame count before capture (default 60)
//!   --view <x,z,yaw,pitch[,height]>   spawn-camera override

mod camera;
mod render;
mod world;

use bevy::pbr::MaterialPlugin;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, Window, WindowPlugin, WindowResolution};

use render::ambient::spawn_ambient;
use render::camera::{
    CursorGrabbed, SpawnParams, input_and_update, mouse_look, spawn_camera, update_camera,
};
use render::wind::{Wind, wind_sway};
use render::hud::{spawn_hud, update_hud};
use render::material::{EmbeddedShaderPlugin, ForestMaterial};
use render::screenshot::{ScreenshotConfig, add_screenshot_systems};
use render::sky::spawn_sky;
use render::sun::spawn_sun;
use render::visibility::update_visibility;
use render::world::spawn_world;

/// Parsed CLI arguments (verbatim from v1).
#[derive(Default)]
struct CliArgs {
    /// Output path and warm-up frame count, e.g. `--screenshot out.png --frames 90`.
    screenshot: Option<(String, u32)>,
    /// Camera override: (x, z, yaw, pitch, height)
    view: Option<(f32, f32, f32, f32, Option<f32>)>,
}

fn args_next_u32<I: Iterator<Item = String>>(it: &mut I, _name: &str) -> u32 {
    it.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(60)
}

fn parse_args() -> CliArgs {
    let mut args = CliArgs::default();
    let mut it = std::env::args().skip(1);
    let mut view_path_x: Option<f32> = None;
    let mut view_z: Option<f32> = None;
    let mut view_yaw: Option<f32> = None;
    let mut view_pitch: Option<f32> = None;
    let mut view_height: Option<f32> = None;
    while let Some(a) = it.next() {
        match a.as_str() {
            "--screenshot" => {
                let path = it.next().expect("--screenshot needs an output path");
                args.screenshot = Some((path, 60));
            }
            "--frames" => {
                let n = args_next_u32(&mut it, "--frames");
                if let Some((path, _)) = &args.screenshot {
                    args.screenshot = Some((path.clone(), n));
                } else {
                    args.screenshot = Some(("screenshot.png".to_string(), n));
                }
            }
            "--view" => {
                let v = it.next().expect("--view needs x,z,yaw,pitch[,height]");
                let parts: Vec<f32> = v
                    .split(',')
                    .map(|p| p.parse::<f32>().expect("--view coordinate"))
                    .collect();
                // decode with optional height (fifth element)
                let (x, z, yaw, pitch) = (
                    parts.first().copied().unwrap_or(2048.0),
                    parts.get(1).copied().unwrap_or(2950.0),
                    parts.get(2).copied().unwrap_or(0.42),
                    parts.get(3).copied().unwrap_or(-0.05),
                );
                let height = parts.get(4).copied();
                view_path_x = Some(x);
                view_z = Some(z);
                view_yaw = Some(yaw);
                view_pitch = Some(pitch);
                view_height = height;
            }
            other => eprintln!("ignoring unknown argument: {other}"),
        }
    }
    if let (Some(x), Some(z), Some(yaw), Some(pitch)) = (view_path_x, view_z, view_yaw, view_pitch)
    {
        args.view = Some((x, z, yaw, pitch, view_height));
    }
    args
}

fn main() {
    let cli = parse_args();
    let screenshot_mode = cli.screenshot.is_some();

    let mut app = App::new();

    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Inkling Forest".to_string(),
            resolution: WindowResolution::new(1280, 800),
            resizable: true,
            visible: true,
            ..default()
        }),
        primary_cursor_options: if screenshot_mode {
            None
        } else {
            Some(CursorOptions {
                grab_mode: CursorGrabMode::Locked,
                ..default()
            })
        },
        ..default()
    }))
    .add_plugins(EmbeddedShaderPlugin)
    .add_plugins(MaterialPlugin::<ForestMaterial>::default());

    // Spawn camera parameters (view override or defaults).
    let view = cli.view.unwrap_or((
        SpawnParams::DEFAULT_X,
        SpawnParams::DEFAULT_Z,
        SpawnParams::DEFAULT_YAW,
        SpawnParams::DEFAULT_PITCH,
        None,
    ));
    app.insert_resource(SpawnParams {
        x: view.0,
        z: view.1,
        yaw: view.2,
        pitch: view.3,
        height: view.4,
    });

    // Wind state: trees sway when on.
    app.insert_resource(Wind::default());

    // Pointer-grab bookkeeping (non-screenshot mode only).
    if !screenshot_mode {
        app.insert_resource(CursorGrabbed { grabbed: true });
    }

    if let Some((path, frames)) = &cli.screenshot {
        app.insert_resource(ScreenshotConfig {
            path: path.clone(),
            frames: *frames,
        });
    }

    // Startup: build the world (terrain + trees + proxies), spawn the
    // camera, sun, sky and HUD.
    if !screenshot_mode {
        app.add_systems(Startup, spawn_ambient);
    }

    app.add_systems(
        Startup,
        (spawn_world, spawn_camera, spawn_sun, spawn_sky, spawn_hud).chain(),
    );

    if screenshot_mode {
        // Capture-then-exit: no input systems, no cursor grab.
        add_screenshot_systems(&mut app);
        app.add_systems(
            Update,
            (update_visibility, update_camera, wind_sway, update_hud).chain(),
        );
    } else {
        // Interactive: held keys + one-shot keys apply before the camera
        // transform is written.
        app.add_systems(
            Update,
            (
                mouse_look,
                input_and_update,
                update_visibility,
                update_camera,
                wind_sway,
                update_hud,
            )
                .chain(),
        );
    }

    app.run();
}
