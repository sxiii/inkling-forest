//! World: heightmap, terrain, forest placement, tree species, atlas, GI bake.

pub mod atlas;
pub mod bake;
pub mod field;
pub mod forest;
pub mod heightmap;
pub mod mesh;
pub mod terrain;
pub mod trees;

pub use forest::GRID_CELLS;
pub use heightmap::terrain_height;
