//! HUD: persistent fullscreen sprite overlay.
//!
//! Text is rasterized CPU-side with fontdue into an RGBA canvas that feeds a
//! single fullscreen [`Sprite`]. This deliberately bypasses the bevy_text
//! component stack: mutating `Text` entities never reliably re-extracts in
//! release builds in this environment (static text renders crisply, but any
//! per-frame text change shows up garbled).
//!
//! The overlay re-renders only when the actual text changes, and it does so
//! by mutating the persistent canvas [`Image`] in place (`images.get_mut` +
//! `.data = ...`), leaving the texture alive and the sprite untouched. This
//! avoids both the per-refresh image replacement churn of adding a new image
//! and the sprite/material rewiring that happens when the sprite's handle is
//! swapped. Only a viewport resize recreates the image (the extent is baked
//! into the descriptor), and that path is rare.
//!
//! Lines (same layout as the previous build):
//!   0 title   "INKLING-FOREST"                       26px bold  cream   left
//!   1 "{fps} FPS  |  {RUN|FLY}  |  WIND on/off"     24px reg   light blue left
//!   2 "POS  {x}, {z}"                                24px reg   light blue right
//!   3 "AGL  {y}m"                                    24px reg   light blue right
//!   4 "TREES  {n} total  |  {n} streamed near"       24px reg   light blue right
//!   5 "WASD / arrows move  |  Mouse look  |  ..."     20px reg   dark    left
//!   6 "V fly  |  F route  |  1-3 music  |  N day/night  |  ..." 20px reg dark left

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use std::time::Instant;

use crate::camera::CameraRig;
use crate::render::wind::Wind;
use crate::render::world::WorldAssets;

const HUD_UPDATE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(120);
const FPS_UPDATE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);
const MARGIN: f32 = 18.0;
const LINE_COUNT: usize = 7;

const FONT_DIRS: [&str; 3] = [
    "/usr/share/fonts/TTF",
    "/usr/share/fonts/truetype/dejavu",
    "/usr/share/fonts/dejavu-sans-fonts",
];

fn read_font(file: &str) -> Vec<u8> {
    FONT_DIRS
        .iter()
        .find_map(|dir| std::fs::read(format!("{dir}/{file}")).ok())
        .unwrap_or_else(|| panic!("failed to find {file} in {FONT_DIRS:?}"))
}

/// The two fonts the HUD is rendered with (regular + bold).
#[derive(Clone)]
pub struct HudFonts {
    regular: fontdue::Font,
    bold: fontdue::Font,
}

impl HudFonts {
    pub fn load() -> Self {
        let regular_bytes = read_font("DejaVuSans.ttf");
        let bold_bytes = read_font("DejaVuSans-Bold.ttf");
        let regular =
            fontdue::Font::from_bytes(regular_bytes.as_slice(), fontdue::FontSettings::default())
                .expect("failed to parse DejaVuSans.ttf");
        let bold =
            fontdue::Font::from_bytes(bold_bytes.as_slice(), fontdue::FontSettings::default())
                .expect("failed to parse DejaVuSans-Bold.ttf");
        HudFonts { regular, bold }
    }
}

/// One line of text with its layout attributes.
struct HudLineSpec {
    size: f32,
    bold: bool,
    align: Align,
    color: [f32; 3],
    y: f32, // line top in pixels
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Right,
}

/// Builds the layout spec for line `idx` given the viewport height and the
/// window scale factor (physical = logical * scale).
fn line_spec(idx: usize, viewport_h: f32, scale: f32) -> HudLineSpec {
    let m = MARGIN * scale;
    match idx {
        0 => HudLineSpec {
            size: 26.0 * scale,
            bold: true,
            align: Align::Left,
            color: [1.0, 0.95, 0.75],
            y: m,
        },
        1 => HudLineSpec {
            size: 24.0 * scale,
            bold: false,
            align: Align::Left,
            color: [0.85, 0.9, 0.95],
            y: m + 38.0 * scale,
        },
        2 => HudLineSpec {
            size: 24.0 * scale,
            bold: false,
            align: Align::Right,
            color: [0.85, 0.9, 0.95],
            y: m,
        },
        3 => HudLineSpec {
            size: 24.0 * scale,
            bold: false,
            align: Align::Right,
            color: [0.85, 0.9, 0.95],
            y: m + 32.0 * scale,
        },
        4 => HudLineSpec {
            size: 24.0 * scale,
            bold: false,
            align: Align::Right,
            color: [0.85, 0.9, 0.95],
            y: m + 64.0 * scale,
        },
        5 => HudLineSpec {
            size: 20.0 * scale,
            bold: false,
            align: Align::Left,
            color: [0.22, 0.24, 0.28],
            y: viewport_h - 62.0 * scale,
        },
        _ => HudLineSpec {
            size: 20.0 * scale,
            bold: false,
            align: Align::Left,
            color: [0.22, 0.24, 0.28],
            y: viewport_h - 40.0 * scale,
        },
    }
}

/// Blends a straight-alpha source pixel over the canvas (in place).
fn blend_pixel(canvas: &mut [u8], idx: usize, src_rgb: [f32; 3], src_a: f32) {
    let da = canvas[idx + 3] as f32 / 255.0;
    let out_a = src_a + da * (1.0 - src_a);
    if out_a <= 0.001 {
        canvas[idx] = 0;
        canvas[idx + 1] = 0;
        canvas[idx + 2] = 0;
        canvas[idx + 3] = 0;
        return;
    }
    let ia = 1.0 / out_a;
    for ch in 0..3 {
        let out =
            (src_rgb[ch] * src_a + (canvas[idx + ch] as f32 / 255.0) * da * (1.0 - src_a)) * ia;
        canvas[idx + ch] = (out.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    canvas[idx + 3] = (out_a * 255.0).round() as u8;
}

/// Rasterizes one line of text into the canvas (shadow pass + main pass).
fn draw_line(
    canvas: &mut [u8],
    viewport_w: u32,
    viewport_h: u32,
    fonts: &HudFonts,
    line: &HudLineSpec,
    text: &str,
    scale: f32,
) {
    let font = if line.bold {
        &fonts.bold
    } else {
        &fonts.regular
    };
    let size = line.size;

    let metrics = font
        .horizontal_line_metrics(size)
        .unwrap_or(fontdue::LineMetrics {
            ascent: size * 0.9,
            descent: -size * 0.3,
            line_gap: 0.0,
            new_line_size: size,
        });

    // Measure the line width to anchor it.
    let mut line_w = 0.0f32;
    for ch in text.chars() {
        let (m, _img) = font.rasterize(ch, size);
        line_w += m.advance_width;
    }

    let baseline = line.y + metrics.ascent;
    let margin = MARGIN * scale;
    let start_x = match line.align {
        Align::Left => margin,
        Align::Right => viewport_w as f32 - margin - line_w,
    };

    let mut cursor_x = start_x;
    for ch in text.chars() {
        let (m, img) = font.rasterize(ch, size);
        let advance = m.advance_width;
        if m.width > 0 && m.height > 0 {
            let glyph_left = cursor_x + m.xmin as f32;
            let glyph_top = baseline - (m.ymin as f32 + m.height as f32);
            let glyph_left_i = glyph_left.round() as i32;
            let glyph_top_i = glyph_top.round() as i32;
            let glyph_w = m.width as i32;
            let glyph_h = m.height as i32;
            let canvas_w = viewport_w as i32;
            let canvas_h = viewport_h as i32;

            // Main pass (no drop shadow — it doubled the text under itself).
            let color = line.color;
            for row in 0..glyph_h {
                for col in 0..glyph_w {
                    let px = (row * glyph_w + col) as usize;
                    if px >= img.len() {
                        continue;
                    }
                    let alpha = img[px] as f32 / 255.0;
                    if alpha <= 0.0 {
                        continue;
                    }
                    let cx = glyph_left_i + col;
                    let cy = glyph_top_i + row;
                    if cx < 0 || cy < 0 || cx >= canvas_w || cy >= canvas_h {
                        continue;
                    }
                    let idx = ((cy * canvas_w + cx) as usize) * 4;
                    blend_pixel(canvas, idx, color, alpha);
                }
            }
        }
        cursor_x += advance;
    }
}

/// Rasterizes all lines into a fresh RGBA canvas matching the viewport.
/// Returns the raw `width * height * 4` pixel data.
fn render_canvas(
    fonts: &HudFonts,
    texts: &[String; LINE_COUNT],
    viewport_w: u32,
    viewport_h: u32,
    scale: f32,
) -> Vec<u8> {
    let mut canvas = vec![0u8; (viewport_w * viewport_h * 4) as usize];
    for (idx, text) in texts.iter().enumerate() {
        let spec = line_spec(idx, viewport_h as f32, scale);
        draw_line(
            &mut canvas,
            viewport_w,
            viewport_h,
            fonts,
            &spec,
            text,
            scale,
        );
    }
    canvas
}

/// Builds the persistent fullscreen canvas image for the given viewport size.
fn build_canvas_image(
    fonts: &HudFonts,
    texts: &[String; LINE_COUNT],
    viewport_w: u32,
    viewport_h: u32,
    scale: f32,
) -> Image {
    let data = render_canvas(fonts, texts, viewport_w, viewport_h, scale);
    Image::new(
        Extent3d {
            width: viewport_w,
            height: viewport_h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Persistent HUD state.
#[derive(Resource)]
pub struct Hud {
    pub fonts: HudFonts,
    /// The fullscreen sprite entity.
    pub sprite: Entity,
    /// The persistent canvas [`Image`] handle (mutated in place on refresh).
    pub image_handle: Handle<Image>,
    pub last_viewport: Option<(u32, u32)>,
    /// Current window scale factor (physical = logical * scale).
    pub scale: f32,
    pub last_update: Instant,
    pub frames: u32,
    pub fps_timer: Instant,
    pub fps: f32,
    pub last_texts: [String; LINE_COUNT],
}

/// Startup system: spawn the fullscreen sprite with an initial (empty) canvas.
pub fn spawn_hud(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let fonts = HudFonts::load();

    let (viewport_w, viewport_h, scale, logical_w, logical_h) = windows
        .iter()
        .next()
        .map(|w| {
            (
                w.physical_width(),
                w.physical_height(),
                w.scale_factor(),
                w.resolution.width(),
                w.resolution.height(),
            )
        })
        .unwrap_or((1280, 800, 1.0, 1280.0, 800.0));

    let texts: [String; LINE_COUNT] = std::array::from_fn(|_| String::new());
    let handle = images.add(build_canvas_image(
        &fonts, &texts, viewport_w, viewport_h, scale,
    ));

    // The sprite is drawn in logical 2D units (1 unit = 1 logical px); the
    // canvas is physical, so we scale the texture to exactly the logical
    // viewport to avoid a double-size/doubled drawing.
    let sprite = commands
        .spawn((
            Sprite {
                image: handle.clone(),
                custom_size: Some(Vec2::new(logical_w, logical_h)),
                ..Default::default()
            },
            // Only the UI camera sees this layer; the 3D camera keeps layer 0.
            RenderLayers::layer(1),
            Transform::default(),
        ))
        .id();

    commands.insert_resource(Hud {
        fonts,
        sprite,
        image_handle: handle,
        scale,
        last_viewport: None,
        last_update: Instant::now() - HUD_UPDATE_INTERVAL, // force first refresh
        frames: 0,
        fps_timer: Instant::now(),
        fps: 0.0,
        last_texts: std::array::from_fn(|_| String::new()),
    });
}

/// Per-frame HUD refresh. Only rebuilds the overlay when the texts actually
/// changed (or the viewport moved), keeping steady-state cost at zero.
pub fn update_hud(
    mut hud: ResMut<Hud>,
    mut images: ResMut<Assets<Image>>,
    mut sprites: Query<&mut Sprite>,
    rig: Res<CameraRig>,
    wind: Res<Wind>,
    world: Res<WorldAssets>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    // FPS bookkeeping (every frame, untimed by staleness).
    hud.frames += 1;
    let fps_elapsed = hud.fps_timer.elapsed();
    if fps_elapsed >= FPS_UPDATE_INTERVAL {
        hud.fps = hud.frames as f32 / fps_elapsed.as_secs_f32();
        hud.frames = 0;
        hud.fps_timer = Instant::now();
    }

    // Viewport size (physical px) + window scale factor.
    let (viewport_w, viewport_h, scale) = windows
        .iter()
        .next()
        .map(|w| (w.physical_width(), w.physical_height(), w.scale_factor()))
        .unwrap_or((1280, 800, 1.0));
    hud.scale = scale;

    let viewport_changed = hud.last_viewport != Some((viewport_w, viewport_h));
    let stale = hud.last_update.elapsed() >= HUD_UPDATE_INTERVAL || viewport_changed;
    if !stale {
        return;
    }
    hud.last_update = Instant::now();

    let mode = if rig.fly { "FLY" } else { "RUN" };
    let fps = hud.fps;

    let texts = [
        "INKLING-FOREST".to_string(),
        format!(
            "{:.0} FPS  |  {}  |  WIND {}",
            fps,
            mode,
            if wind.on { "on" } else { "off" }
        ),
        format!("POS  {:.0}, {:.0}", rig.pos[0], rig.pos[2]),
        format!(
            "AGL  {:.1}m",
            rig.pos[1] - world.field.height(rig.pos[0], rig.pos[2])
        ),
        format!(
            "TREES  {} total  |  {} streamed near",
            world.total_trees, world.streamed_trees
        ),
        "WASD / arrows move  |  Mouse look  |  Shift sprint  |  Space jump".to_string(),
        "V fly  |  F route  |  1-3 music  |  T wind  |  N day/night  |  Esc release  |  F11 fullscreen".to_string(),
    ];

    if !viewport_changed && texts == hud.last_texts {
        return;
    }
    hud.last_texts = texts.clone();
    hud.last_viewport = Some((viewport_w, viewport_h));

    if viewport_changed {
        // Extent is baked into the descriptor — recreate the image and rewire.
        let logical_w = windows
            .iter()
            .next()
            .map(|w| w.resolution.width())
            .unwrap_or(1280.0);
        let logical_h = windows
            .iter()
            .next()
            .map(|w| w.resolution.height())
            .unwrap_or(800.0);
        let new_image = build_canvas_image(&hud.fonts, &texts, viewport_w, viewport_h, scale);
        let new_handle = images.add(new_image);
        if let Ok(mut sprite) = sprites.get_mut(hud.sprite) {
            sprite.custom_size = Some(Vec2::new(logical_w, logical_h));
            let old = std::mem::replace(&mut sprite.image, new_handle.clone());
            hud.image_handle = new_handle;
            images.remove(old.id());
        }
    } else {
        // In-place mutation: same extent, so just replace the pixel data.
        // The guard marks the asset Modified on drop and the render world
        // re-uploads the texture.
        let data = render_canvas(&hud.fonts, &texts, viewport_w, viewport_h, scale);
        if let Some(mut image) = images.get_mut(&hud.image_handle) {
            image.data = Some(data);
        }
    }
}
