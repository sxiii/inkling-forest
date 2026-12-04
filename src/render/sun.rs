//! Sun: directional light, cascaded shadows, shadow map resource, sun disk.

use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLight, DirectionalLightShadowMap,
    SunDisk,
};
use bevy::prelude::*;

use crate::render::material::sun_light_direction;

/// Cascaded shadow config. Kept in range of the LOD chain: full trees out to
/// ~96m, voxel to ~330m, proxies to ~700m. First cascade far bound 40m,
/// maximum 450m (covers the near/mid range crisply).
pub fn cascade_shadow_config() -> CascadeShadowConfig {
    CascadeShadowConfigBuilder {
        first_cascade_far_bound: 25.0,
        maximum_distance: 320.0,
        overlap_proportion: 0.2,
        ..default()
    }
    .build()
}

/// Startup system: insert the shadow map resource and spawn the sun.
pub fn spawn_sun(mut commands: Commands) {
    commands.insert_resource(DirectionalLightShadowMap {
        size: crate::render::quality::value("INKLING_SHADOW_MAP", 4096) as usize,
    });

    commands.spawn((
        DirectionalLight {
            // The custom scene material ignores the DirectionalLight
            // illuminance and uses its own sun intensity; the light's
            // shadow_maps_enabled flag is what matters here.
            shadow_maps_enabled: crate::render::quality::flag("INKLING_SHADOWS"),
            ..default()
        },
        // The light shines along the local -Z axis; looking_to makes -Z
        // point along the direction from the sun toward the scene.
        Transform::default().looking_to(sun_light_direction(), Vec3::Y),
        cascade_shadow_config(),
        SunDisk::EARTH,
    ));
}
