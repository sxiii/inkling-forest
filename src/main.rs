//! Inkling Forest: Rust + Bevy rendering of a large realistic forest.
//!
//! Runs a big terrain, forest LOD chain (near / mid / far) and a little game.
//! CLI:
//!   --help, -h            print this help message and exit
//!   --version             print version information and exit
//!   --screenshot <path>   capture the primary window after N frames
//!   --frames <n>          hold-frame count before capture (default 60)
//!   --view <x,z,yaw,pitch[,height]>   spawn-camera override
//!   --flythrough <seconds>  loop the built-in mult-height camera route
//!   --capture-every <frames>  save numbered screenshots during a flythrough
//!
//! Pre-existing clippy lint suppressions (from v1, not related to current changes):
#![allow(clippy::too_many_arguments)]
#![allow(clippy::excessive_precision)]

mod camera;
mod render;
mod world;

use bevy::pbr::MaterialPlugin;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, Window, WindowPlugin, WindowResolution};

use render::ambient::{spawn_ambient, update_music, update_proximity_audio};
use render::camera::{
    CursorGrabbed, SpawnParams, input_and_update, mouse_look, spawn_camera, update_camera,
};
use render::day_cycle::{DayCycle, spawn_weather, update_day_cycle};
use render::features::{animate_water, spawn_landmarks};
use render::flythrough::{Flythrough, update_flythrough};
use render::hud::{spawn_hud, update_hud};
use render::material::{EmbeddedShaderPlugin, ForestMaterial};
use render::screenshot::{ScreenshotConfig, add_screenshot_systems};
use render::sky::spawn_sky;
use render::sun::spawn_sun;
use render::visibility::update_visibility;
use render::wind::{Wind, wind_sway};
use render::world::spawn_world;

/// Parsed CLI arguments (verbatim from v1).
#[derive(Default)]
struct CliArgs {
    /// Output path and warm-up frame count, e.g. `--screenshot out.png --frames 90`.
    screenshot: Option<(String, u32)>,
    /// Camera override: (x, z, yaw, pitch, height)
    view: Option<(f32, f32, f32, f32, Option<f32>)>,
    /// Loop the built-in multi-height route over this many seconds.
    flythrough: Option<f32>,
    /// Capture numbered screenshots at this frame interval.
    capture_every: Option<u32>,
    /// Print help text and exit
    help: bool,
    /// Print version information and exit
    version: bool,
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn args_next_u32<I: Iterator<Item = String>>(it: &mut I, name: &str) -> u32 {
    let value = match it.next() {
        Some(s) => s
            .parse::<u32>()
            .unwrap_or_else(|_| panic!("{name} needs a positive integer")),
        None => panic!("{name} needs a positive integer"),
    };
    if value == 0 {
        panic!("{name} needs a positive integer");
    }
    value
}

fn args_next_f32<I: Iterator<Item = String>>(it: &mut I, name: &str) -> f32 {
    let value = it
        .next()
        .unwrap_or_else(|| panic!("{name} needs a positive number"))
        .parse::<f32>()
        .unwrap_or_else(|_| panic!("{name} needs a positive number"));
    if !value.is_finite() || value <= 0.0 {
        panic!("{name} needs a positive number");
    }
    value
}

fn print_help() {
    println!(
        "Inkling Forest v{} — realistic forest demo built on the Bevy engine

USAGE:
    inkling-forest [OPTIONS]

OPTIONS:
    --help, -h            Print this help message and exit
    --version             Print version information and exit
    --screenshot <path>   Capture the primary window after N frames
    --frames <n>          Hold-frame count before capture (default 60)
    --view <x,z,yaw,pitch[,height]>  Spawn-camera override
    --flythrough <seconds>  Loop a multi-height camera route (F toggles in interactive mode)
    --capture-every <frames>  Save numbered screenshots during a flythrough

Examples:
    inkling-forest                       # interactive mode
    inkling-forest --screenshot out.png --frames 90
    inkling-forest --view 2048,2950,0.42,-0.05
    inkling-forest --screenshot flight.png --frames 18000 --flythrough 300 --capture-every 3600",
        VERSION
    );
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
            "--help" | "-h" => {
                args.help = true;
            }
            "--version" => {
                args.version = true;
            }
            "--screenshot" => {
                let path = match it.next() {
                    Some(p) => p,
                    None => panic!("--screenshot needs an output path"),
                };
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
            "--flythrough" => {
                args.flythrough = Some(args_next_f32(&mut it, "--flythrough"));
            }
            "--capture-every" => {
                args.capture_every = Some(args_next_u32(&mut it, "--capture-every"));
                if args.screenshot.is_none() {
                    args.screenshot = Some(("screenshot.png".to_string(), 60));
                }
            }
            "--view" => {
                let v = match it.next() {
                    Some(v) => v,
                    None => panic!("--view needs x,z,yaw,pitch[,height]"),
                };
                let parts: Vec<f32> = v
                    .split(',')
                    .map(|p| p.trim().parse::<f32>())
                    .collect::<Result<_, _>>()
                    .expect("--view coordinates must be comma-separated floats");
                if parts.len() < 4 {
                    panic!("--view needs at least 4 values: x,z,yaw,pitch[,height]");
                }
                // decode with optional height (fifth element)
                let (x, z, yaw, pitch) = (parts[0], parts[1], parts[2], parts[3]);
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

    if cli.help {
        print_help();
        std::process::exit(0);
    }
    if cli.version {
        println!("{}", VERSION);
        std::process::exit(0);
    }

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
    app.insert_resource(Flythrough::new(
        cli.flythrough.unwrap_or(300.0),
        cli.flythrough.is_some(),
    ));
    app.insert_resource(DayCycle::default());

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
            capture_every: cli.capture_every,
        });
    }

    // Startup: build the world (terrain + trees + proxies), spawn the
    // camera, sun, sky and HUD.
    if !screenshot_mode {
        app.add_systems(Startup, spawn_ambient);
    }

    app.add_systems(
        Startup,
        (
            spawn_world,
            spawn_landmarks,
            spawn_camera,
            spawn_sun,
            spawn_sky,
            spawn_hud,
            spawn_weather,
        )
            .chain(),
    );

    if screenshot_mode {
        // Capture-then-exit: no input systems, no cursor grab.
        add_screenshot_systems(&mut app);
        app.add_systems(
            Update,
            (
                update_flythrough,
                update_day_cycle,
                animate_water,
                update_visibility,
                update_camera,
                wind_sway,
                update_hud,
            )
                .chain(),
        );
    } else {
        // Interactive: held keys + one-shot keys apply before the camera
        // transform is written.
        app.add_systems(
            Update,
            (
                mouse_look,
                input_and_update,
                update_flythrough,
                update_music,
                update_proximity_audio,
                update_day_cycle,
                animate_water,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_cli_options_require_positive_values() {
        let mut valid = vec!["3600".to_string()].into_iter();
        assert_eq!(args_next_u32(&mut valid, "--capture-every"), 3600);

        let mut zero = vec!["0".to_string()].into_iter();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                args_next_u32(&mut zero, "--capture-every")
            }))
            .is_err()
        );
    }

    #[test]
    fn flythrough_duration_requires_positive_finite_value() {
        let mut valid = vec!["300".to_string()].into_iter();
        assert_eq!(args_next_f32(&mut valid, "--flythrough"), 300.0);

        let mut infinite = vec!["inf".to_string()].into_iter();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                args_next_f32(&mut infinite, "--flythrough")
            }))
            .is_err()
        );
    }
}
