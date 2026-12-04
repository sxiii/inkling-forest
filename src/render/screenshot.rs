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
use bevy::render::view::screenshot::{save_to_disk, Screenshot, ScreenshotCaptured};

/// Screenshot mode configuration from the CLI (--screenshot / --frames).
#[derive(Resource)]
pub struct ScreenshotConfig {
    pub path: String,
    pub frames: u32,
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
    if counter.0 % 10 == 0 {
        info!("screenshot: frame {}", counter.0);
    }
    if counter.0 == config.frames {
        let path = config.path.clone();
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()))
            .observe(exit_after_screenshot);
    }
}

/// Observer: send AppExit::Success once the screenshot has been captured.
fn exit_after_screenshot(
    _: On<ScreenshotCaptured>,
    mut writer: MessageWriter<AppExit>,
) {
    writer.write(AppExit::Success);
}

/// Adds the screenshot systems to the Update schedule (screenshot mode only).
pub fn add_screenshot_systems(app: &mut App) {
    app.init_resource::<FrameCounter>()
        .add_systems(Update, capture_after_frames);
}
