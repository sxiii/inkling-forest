//! Streaming around the camera: per-tree LOD entities for nearby cells,
//! ground cover for the closest cells, impostor cards elsewhere.

use bevy::camera::visibility::Visibility;
use bevy::light::NotShadowCaster;
use bevy::mesh::Mesh3d;
use bevy::prelude::*;

use crate::camera::CameraRig;
use crate::render::world::{
    GROUND_IN, GROUND_OUT, MID_END, STREAM_IN, STREAM_OUT, WorldAssets, cell_center_xz,
    mesh_from_out, spawn_cell_trees,
};
use crate::world::GRID_CELLS;
use crate::world::forest::build_groundcover_cell;

const TREE_CELLS_PER_FRAME: usize = 6;
const GROUND_CELLS_PER_FRAME: usize = 2;

fn remove_ground_mesh(meshes: &mut Assets<Mesh>, mesh: Option<Handle<Mesh>>) {
    if let Some(mesh) = mesh {
        meshes.remove(mesh.id());
    }
}

fn ground_needs_build(distance: f32, built: bool) -> bool {
    distance < GROUND_IN && !built
}

pub fn update_visibility(
    mut commands: Commands,
    mut world: ResMut<WorldAssets>,
    rig: Res<CameraRig>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut vis: Query<&mut Visibility>,
) {
    let (cx, cz) = (rig.pos[0], rig.pos[2]);
    let unlimited = !world.warm;
    world.warm = true;

    let mut want_trees: Vec<(f32, usize)> = Vec::new();
    let mut want_ground: Vec<(f32, usize)> = Vec::new();
    for cell in 0..GRID_CELLS * GRID_CELLS {
        let (x, z) = cell_center_xz(cell);
        let d = (x - cx).hypot(z - cz);
        if !world.cells[cell].is_empty() {
            if d < STREAM_IN
                && world.tree_entities[cell].is_none()
                && crate::render::quality::flag("INKLING_TREES")
            {
                want_trees.push((d, cell));
            } else if d > STREAM_OUT
                && let Some(list) = world.tree_entities[cell].take()
            {
                world.streamed_trees -= list.len() / 2;
                for e in list {
                    commands.entity(e).despawn();
                }
            }
            // impostors are only needed where mid trees have faded
            let show = d > MID_END - 46.0;
            if show != world.proxy_visible[cell] {
                world.proxy_visible[cell] = show;
                if let Some(e) = world.proxy_per_cell[cell]
                    && let Ok(mut v) = vis.get_mut(e)
                {
                    *v = if show {
                        Visibility::Visible
                    } else {
                        Visibility::Hidden
                    };
                }
            }
        }
        if ground_needs_build(d, world.ground_built[cell])
            && crate::render::quality::flag("INKLING_GROUND")
        {
            want_ground.push((d, cell));
        } else if d > GROUND_OUT
            && let Some(e) = world.ground[cell].take()
        {
            commands.entity(e).despawn();
            remove_ground_mesh(&mut meshes, world.ground_meshes[cell].take());
            world.ground_built[cell] = false;
        }
    }

    want_trees.sort_by(|a, b| a.0.total_cmp(&b.0));
    let budget = if unlimited {
        usize::MAX
    } else {
        TREE_CELLS_PER_FRAME
    };
    for &(_, cell) in want_trees.iter().take(budget) {
        let list = spawn_cell_trees(&mut commands, &world, cell);
        world.streamed_trees += list.len() / 2;
        world.tree_entities[cell] = Some(list);
    }

    want_ground.sort_by(|a, b| a.0.total_cmp(&b.0));
    let budget = if unlimited {
        usize::MAX
    } else {
        GROUND_CELLS_PER_FRAME
    };
    for &(_, cell) in want_ground.iter().take(budget) {
        let m = build_groundcover_cell(&world.field, cell, &world.cells[cell]);
        world.ground_built[cell] = true;
        if m.indices.is_empty() {
            continue;
        }
        let mesh = meshes.add(mesh_from_out(&m));
        let e = commands
            .spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(world.material.clone()),
                Transform::default(),
                NotShadowCaster,
            ))
            .id();
        world.ground[cell] = Some(e);
        world.ground_meshes[cell] = Some(mesh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_ground_cells_are_not_queued_again() {
        assert!(ground_needs_build(GROUND_IN - 1.0, false));
        assert!(!ground_needs_build(GROUND_IN - 1.0, true));
        assert!(!ground_needs_build(GROUND_IN, false));
    }

    #[test]
    fn streamed_out_ground_meshes_are_removed_from_assets() {
        let mut meshes = Assets::<Mesh>::default();
        let mesh = meshes.add(Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::RENDER_WORLD,
        ));
        let id = mesh.id();
        assert!(meshes.get(id).is_some());

        remove_ground_mesh(&mut meshes, Some(mesh));

        assert!(meshes.get(id).is_none());
    }
}
