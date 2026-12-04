//! Sky: earth atmosphere (scattering, sun disk, aerial view).

use bevy::light::{Atmosphere, atmosphere::ScatteringMedium};
use bevy::prelude::*;

/// Startup system: register the scattering medium and spawn the atmosphere entity.
///
/// The `Atmosphere` component auto-requires `GlobalTransform`; its `on_add`
/// hook positions the sphere at `-Y * inner_radius` (Earth scale), so no
/// explicit Transform is needed.
pub fn spawn_sky(
    mut commands: Commands,
    mut scattering_mediums: ResMut<Assets<ScatteringMedium>>,
) {
    let medium = scattering_mediums.add(ScatteringMedium::earth(256, 256));
    commands.spawn(Atmosphere::earth(medium));
}
