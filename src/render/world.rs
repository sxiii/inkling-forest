//! World construction and streaming: terrain, per-tree full/mid LOD entities
//! (streamed around the camera), far impostor cards per cell and near ground
//! cover, all with one [`ForestMaterial`].

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{Visibility, VisibilityRange};
use bevy::image::{Image, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, Mesh, Mesh3d, MeshTag, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::render::material::{ForestMaterial, tint_tag};
use crate::render::wind::SwayTree;
use crate::world::atlas::{ATLAS, Atlas, MIP_LEVELS, tile};
use crate::world::bake::{GI_CELLS, bake_irradiance};
use crate::world::field::Field;
use crate::world::forest::{
    GRID_CELLS, TreeInstance, build_proxy_cell, cell_center, find_forest_spawn, partition_cells,
    place_trees,
};
use crate::world::mesh::MeshOut;
use crate::world::terrain::build_terrain;
use crate::world::trees::{Detail, SPECIES, VARIANTS, build_tree};

/// Full-detail trees fade out over FULL_END..FULL_END+FADE.
pub const FULL_END: f32 = 95.0;
/// Mid-detail trees fade out (and impostors fade in) over MID_END..MID_END+FADE.
pub const MID_END: f32 = 360.0;
pub const FADE: f32 = 30.0;
pub const GROUND_END: f32 = 120.0;
const FULL_LOD_DISTANCE_STEPS: f32 = 48.0;
/// Cells whose centre is within this distance have tree entities spawned.
pub const STREAM_IN: f32 = MID_END + FADE + 64.0;
pub const STREAM_OUT: f32 = STREAM_IN + 64.0;
pub const GROUND_IN: f32 = GROUND_END + 90.0;
pub const GROUND_OUT: f32 = GROUND_IN + 64.0;

#[derive(Resource)]
pub struct WorldAssets {
    pub field: Field,
    pub cells: Vec<Vec<TreeInstance>>,
    pub full_meshes: Vec<Handle<Mesh>>,
    pub mid_meshes: Vec<Handle<Mesh>>,
    pub material: Handle<ForestMaterial>,
    pub water_material: Handle<ForestMaterial>,
    pub proxy_per_cell: Vec<Option<Entity>>,
    pub proxy_visible: Vec<bool>,
    pub tree_entities: Vec<Option<Vec<Entity>>>,
    pub ground: Vec<Option<Entity>>,
    pub ground_meshes: Vec<Option<Handle<Mesh>>>,
    /// Tracks completed ground-cover builds, including cells with no geometry.
    pub ground_built: Vec<bool>,
    pub total_trees: usize,
    pub streamed_trees: usize,
    pub warm: bool,
}

/// Forest spawn point chosen at startup (used when no --view is given).
#[derive(Resource)]
pub struct ForestSpawn(pub f32, pub f32);

pub fn mesh_from_out(m: &MeshOut) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, m.colors.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uvs.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, m.uv2.clone());
    mesh.insert_indices(Indices::U32(m.indices.clone()));
    mesh
}

/// Irradiance grid; alpha carries the canopy cover of each 32 m texel for the
/// shader's sun-fleck canopy light.
fn build_irradiance_image(assets: &mut Assets<Image>, field: &Field) -> Handle<Image> {
    let mut data = bake_irradiance();
    let cell = crate::world::heightmap::WORLD_SIZE / GI_CELLS as f32;
    for j in 0..GI_CELLS {
        for i in 0..GI_CELLS {
            let mut d = 0.0;
            for s in 0..16 {
                let x = (i as f32 + (s % 4) as f32 * 0.25 + 0.125) * cell;
                let z = (j as f32 + (s / 4) as f32 * 0.25 + 0.125) * cell;
                d += crate::world::forest::stand_density(field, x, z);
            }
            data[(j * GI_CELLS + i) * 4 + 3] = ((d / 16.0).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    let image = Image::new(
        Extent3d {
            width: GI_CELLS as u32,
            height: GI_CELLS as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    assets.add(image)
}

fn atlas_image(data: Vec<u8>) -> Image {
    let mut image = Image::new_uninit(
        Extent3d {
            width: ATLAS as u32,
            height: ATLAS as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = MIP_LEVELS;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: crate::render::quality::value("INKLING_ANISO", 8).clamp(1, 16) as u16,
        ..default()
    });
    image
}

fn model_index(s: usize, v: usize) -> usize {
    s * VARIANTS + v
}

fn full_lod_end(scale: f32) -> f32 {
    let distance = FULL_END * (0.5 + 0.5 * scale.min(1.0));
    (distance * FULL_LOD_DISTANCE_STEPS / FULL_END).round() * FULL_END / FULL_LOD_DISTANCE_STEPS
}

pub fn spawn_world(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<ForestMaterial>>,
) {
    let t0 = std::time::Instant::now();
    let field = Field::build();
    let trees = place_trees(&field);
    let total_trees = trees.len();
    let cells = partition_cells(&trees);
    drop(trees);

    let mut atlas = Atlas::new();
    atlas.paint_all();

    let mut dims = [[(1.0f32, 1.0f32); VARIANTS]; 3];
    let mut full_meshes = Vec::new();
    let mut mid_meshes = Vec::new();
    let mut tri_full = 0;
    let mut tri_mid = 0;
    for (si, s) in SPECIES.iter().enumerate() {
        for (v, dim) in dims[si].iter_mut().enumerate() {
            let full = build_tree(*s, v, Detail::Full);
            let mid = build_tree(*s, v, Detail::Mid);
            *dim = (full.half_w, full.height);
            if v == 0 {
                atlas.raster_impostor(
                    tile::IMPOSTOR_SIDE + si,
                    &full.mesh,
                    full.half_w,
                    full.height,
                    false,
                );
                atlas.raster_impostor(
                    tile::IMPOSTOR_TOP + si,
                    &full.mesh,
                    full.half_w,
                    full.height,
                    true,
                );
            }
            tri_full += full.mesh.triangle_count();
            tri_mid += mid.mesh.triangle_count();
            full_meshes.push(meshes.add(mesh_from_out(&full.mesh)));
            mid_meshes.push(meshes.add(mesh_from_out(&mid.mesh)));
        }
    }
    // impostors share the variant-0 silhouette; scale other variants by their height
    let atlas_handle = images.add(atlas_image(atlas.build_mips()));
    let irradiance_image = build_irradiance_image(&mut images, &field);
    let forest_mat = ForestMaterial::new(
        irradiance_image,
        atlas_handle,
        Vec4::new(MID_END, MID_END + FADE, GROUND_END - 15.0, GROUND_END),
    );
    let material = materials.add(forest_mat.clone());
    let mut water_mat = forest_mat;
    water_mat.water_time.y = 0.84;
    let water_material = materials.add(water_mat);

    let terrain = build_terrain(&field);
    commands.spawn((
        Mesh3d(meshes.add(mesh_from_out(&terrain))),
        MeshMaterial3d(material.clone()),
        Transform::default(),
    ));
    let mut proxy_per_cell = vec![None; GRID_CELLS * GRID_CELLS];
    for (cell, list) in cells.iter().enumerate() {
        if list.is_empty() || !crate::render::quality::flag("INKLING_PROXIES") {
            continue;
        }
        let m = build_proxy_cell(list, &dims);
        let e = commands
            .spawn((
                Mesh3d(meshes.add(mesh_from_out(&m))),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                Visibility::Visible,
                NotShadowCaster,
            ))
            .id();
        proxy_per_cell[cell] = Some(e);
    }

    let spawn = find_forest_spawn(&field, 2048.0, 2950.0);
    commands.insert_resource(ForestSpawn(spawn.0, spawn.1));
    info!(
        "forest: {} trees, tris/tree full ~{} mid ~{}, built in {:.1}s",
        total_trees,
        tri_full / (3 * VARIANTS),
        tri_mid / (3 * VARIANTS),
        t0.elapsed().as_secs_f32()
    );

    let n = GRID_CELLS * GRID_CELLS;
    commands.insert_resource(WorldAssets {
        field,
        cells,
        full_meshes,
        mid_meshes,
        material,
        water_material,
        proxy_per_cell,
        proxy_visible: vec![true; n],
        tree_entities: vec![None; n],
        ground: vec![None; n],
        ground_meshes: vec![None; n],
        ground_built: vec![false; n],
        total_trees,
        streamed_trees: 0,
        warm: false,
    });
}

pub fn spawn_cell_trees(commands: &mut Commands, world: &WorldAssets, cell: usize) -> Vec<Entity> {
    let mut out = Vec::with_capacity(world.cells[cell].len() * 2);
    let mid_tree_shadows =
        crate::render::quality::flag_with_default("INKLING_MID_TREE_SHADOWS", false);
    for t in &world.cells[cell] {
        let mi = model_index(t.species as usize, t.variant);
        let transform = Transform {
            translation: Vec3::new(t.x, t.base_y, t.z),
            rotation: Quat::from_rotation_y(t.yaw),
            scale: Vec3::splat(t.scale),
        };
        let tag = MeshTag::new(tint_tag(t.tint));
        // small trees switch to mid detail earlier
        let full_end = full_lod_end(t.scale);
        let sway = SwayTree::from_tree(t.x, t.z, t.yaw, t.scale);
        if !crate::render::quality::flag("INKLING_VRANGE") {
            out.push(
                commands
                    .spawn((
                        Mesh3d(world.full_meshes[mi].clone()),
                        MeshMaterial3d(world.material.clone()),
                        tag,
                        transform,
                        sway,
                    ))
                    .id(),
            );
            continue;
        }
        out.push(
            commands
                .spawn((
                    Mesh3d(world.full_meshes[mi].clone()),
                    MeshMaterial3d(world.material.clone()),
                    tag.clone(),
                    transform,
                    sway.clone(),
                    VisibilityRange {
                        start_margin: 0.0..0.0,
                        end_margin: full_end..full_end + FADE * 0.7,
                        use_aabb: false,
                    },
                ))
                .id(),
        );
        let mid_tree = commands
            .spawn((
                Mesh3d(world.mid_meshes[mi].clone()),
                MeshMaterial3d(world.material.clone()),
                tag,
                transform,
                sway,
                VisibilityRange {
                    start_margin: full_end..full_end + FADE * 0.7,
                    end_margin: MID_END..MID_END + FADE,
                    use_aabb: false,
                },
            ))
            .id();
        if !mid_tree_shadows {
            commands.entity(mid_tree).insert(NotShadowCaster);
        }
        out.push(mid_tree);
    }
    out
}

pub fn cell_center_xz(cell: usize) -> (f32, f32) {
    cell_center(cell)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_lod_ranges_have_bounded_unique_values() {
        let mut distances = std::collections::HashSet::new();
        for i in 0..100_000 {
            let scale = i as f32 / 100_000.0 * 1.3;
            distances.insert(full_lod_end(scale).to_bits());
        }

        assert!(distances.len() <= FULL_LOD_DISTANCE_STEPS as usize + 1);
        assert!((FULL_END * 0.5..=FULL_END).contains(&full_lod_end(1.0)));
        assert!(full_lod_end(0.5) <= full_lod_end(1.0));
    }
}
