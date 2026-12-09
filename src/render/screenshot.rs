//! CLI screenshot flow: after N frames, capture the primary window to disk
//! and exit the app.
//!
//! Follows the bevy 0.20 pattern from the render crate: spawn a
//! [`Screenshot`] entity on the primary window, observe `ScreenshotCaptured`
//! to write the image to disk, and observe the same event to send
//! [`AppExit::Success`].

use bevy::app::{AppExit, Update};
use bevy::ecs::message::MessageWriter;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use std::path::Path;

/// Screenshot mode configuration from the CLI (--screenshot / --frames).
#[derive(Resource)]
pub struct ScreenshotConfig {
    pub path: String,
    pub frames: u32,
    pub capture_every: Option<u32>,
}

/// Frame counter (starts at 0).
#[derive(Resource, Default)]
pub struct FrameCounter(pub u32);

/// System: increment the frame counter and, once it reaches the threshold,
/// spawn the [`Screenshot`] entity.
pub fn capture_after_frames(
    mut counter: ResMut<FrameCounter>,
    mut commands: Commands,
    config: Res<ScreenshotConfig>,
) {
    counter.0 += 1;
    if counter.0.is_multiple_of(600) {
        info!("screenshot: frame {}", counter.0);
    }
    let final_capture = counter.0 == config.frames;
    let interval = config.capture_every.unwrap_or(0);
    if final_capture || (interval > 0 && counter.0.is_multiple_of(interval)) {
        let capture_index = if interval > 0 {
            counter.0.div_ceil(interval)
        } else {
            1
        };
        let path = if interval > 0 {
            numbered_path(&config.path, capture_index)
        } else {
            config.path.clone()
        };
        let mut screenshot = commands.spawn(Screenshot::primary_window());
        screenshot.observe(save_to_disk(path));
        if final_capture {
            screenshot.observe(exit_after_screenshot);
        }
    }
}

fn numbered_path(path: &str, index: u32) -> String {
    let path = Path::new(path);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("screenshot");
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("png");
    path.with_file_name(format!("{stem}-{index:04}.{extension}"))
        .to_string_lossy()
        .into_owned()
}

/// Observer: send AppExit::Success once the screenshot has been captured.
fn exit_after_screenshot(_: On<ScreenshotCaptured>, mut writer: MessageWriter<AppExit>) {
    writer.write(AppExit::Success);
}

/// Adds the screenshot systems to the Update schedule (screenshot mode only).
pub fn add_screenshot_systems(app: &mut App) {
    app.init_resource::<FrameCounter>()
        .add_systems(Update, capture_after_frames);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_paths_preserve_directory_and_extension() {
        assert_eq!(
            numbered_path("captures/forest.png", 3),
            "captures/forest-0003.png"
        );
    }

    #[test]
    fn numbered_paths_support_path_without_extension() {
        assert_eq!(numbered_path("forest", 1), "forest-0001.png");
    }
}
