//! Inkling Forest v2 — unified scene material.
//!
//! One [`ForestMaterial`] binds every 3D mesh: terrain, full trees, voxel
//! trees, ground cover and far impostors. Surface kind lives in UV_1.x and the
//! per-tree tint in the mesh tag.

use bevy::asset::{Asset, Handle};
use bevy::image::Image;
use bevy::math::{Vec3, Vec4};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::AlphaMode;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

/// Unified scene material.
///
/// Bind group 3 (the material bind group):
///   binding 0  sun_direction   vec4 (xyz TO sun — raw, shader normalizes — w intensity)
///   binding 1  sun_color       vec4 (rgb + 1.0)
///   binding 2  ambient         vec4 (rgb + 1.0)
///   binding 3  fog_color       vec4 (rgb + 1.0)
///   binding 4  fog_range       vec4 (x start, y end, metres)
///   binding 5  irradiance      vec4 (x strength)
///   binding 6  irradiance_image texture_2d<f32>
///   binding 7  irradiance_sampler sampler (auto-generated from the image)
///   binding 8/9 atlas texture + sampler
///   binding 10 lod             vec4
///   binding 11 water_time      vec4
#[derive(AsBindGroup, Asset, TypePath, Clone, Debug)]
pub struct ForestMaterial {
    /// Daylight direction (xyz = TO sun, raw; the shader normalizes) + intensity in w.
    #[uniform(0)]
    pub sun_direction: Vec4,
    /// Sun light color (rgb).
    #[uniform(1)]
    pub sun_color: Vec4,
    /// Hemisphere ambient color (rgb).
    #[uniform(2)]
    pub ambient: Vec4,
    /// Fog color (rgb).
    #[uniform(3)]
    pub fog_color: Vec4,
    /// Fog range (x = start, y = end, metres).
    #[uniform(4)]
    pub fog_range: Vec4,
    /// Voxel ambient irradiance strength (x).
    #[uniform(5)]
    pub irradiance: Vec4,
    /// Baked 128x128 RGBA8 irradiance grid.
    #[texture(6)]
    #[sampler(7)]
    pub irradiance_image: Handle<Image>,
    /// Procedural foliage / impostor atlas (sRGB, mipmapped).
    #[texture(8)]
    #[sampler(9)]
    pub atlas: Handle<Image>,
    /// x/y impostor fade-in, z/w ground-cover fade-out distances (metres).
    #[uniform(10)]
    pub lod: Vec4,
    /// x = elapsed time for animated water shading.
    #[uniform(11)]
    pub water_time: Vec4,
}

impl ForestMaterial {
    pub const fn new(irradiance_image: Handle<Image>, atlas: Handle<Image>, lod: Vec4) -> Self {
        ForestMaterial {
            // SUN_DIR_RAW = [-0.48, 0.72, 0.50]; the shader normalizes this.
            // Intensity 1.7, sun color [1.0, 0.92, 0.78].
            sun_direction: Vec4::new(-0.48, 0.72, 0.50, 1.7),
            sun_color: Vec4::new(1.0, 0.92, 0.78, 1.0),
            ambient: Vec4::new(0.30, 0.36, 0.46, 1.0),
            fog_color: Vec4::new(0.62, 0.70, 0.80, 1.0),
            // x start, z density (1/m), w max opacity
            fog_range: Vec4::new(30.0, 0.0, 0.00045, 0.92),
            irradiance: Vec4::new(0.35, 0.0, 0.0, 0.0),
            irradiance_image,
            atlas,
            lod,
            water_time: Vec4::ZERO,
        }
    }
}

impl Material for ForestMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://inkling_forest/forest.wesl".into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        if crate::render::quality::flag("INKLING_MASK") {
            "embedded://inkling_forest/forest_prepass.wesl".into()
        } else {
            ShaderRef::Default
        }
    }

    fn alpha_mode(&self) -> AlphaMode {
        if self.water_time.y > 0.5 {
            AlphaMode::Blend
        } else if crate::render::quality::flag("INKLING_MASK") {
            AlphaMode::Mask(0.5)
        } else {
            AlphaMode::Opaque
        }
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Mesh tag encoding a per-tree tint multiplier (tag / 1000); 0 = untinted.
pub fn tint_tag(tint: f32) -> u32 {
    (tint * 1000.0).round().max(1.0) as u32
}

/// Registers the embedded WGSL shader with the bevy asset server at app
/// build time, so the binary works regardless of the working directory.
///
/// The shader file lives in this module's directory (`src/render/forest.wesl`);
/// the embedded path is `embedded://inkling_forest/forest.wesl`.
pub struct EmbeddedShaderPlugin;

impl bevy::app::Plugin for EmbeddedShaderPlugin {
    fn build(&self, app: &mut bevy::app::App) {
        bevy::asset::embedded_asset!(app, "src/render", "forest.wesl");
        bevy::asset::embedded_asset!(app, "src/render", "forest_prepass.wesl");
    }
}

/// Sun direction TO the sun (normalized), used for the DirectionalLight transform.
pub fn sun_direction() -> Vec3 {
    Vec3::new(-0.48, 0.72, 0.50).normalize_or_zero()
}

/// Sun shines from the sun direction; the DirectionalLight transform forward
/// axis points in the direction the light shines (from sun toward the scene).
pub fn sun_light_direction() -> Vec3 {
    -sun_direction()
}
