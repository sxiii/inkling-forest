# AGENTS.md — Inkling Forest

Inkling Forest is a Rust + Bevy rendering demo of a large realistic forest (v2.0.0, edition 2024).

## Build and Run
- Build debug: `cargo build`
- Run interactive: `cargo run`
- Run headless screenshot capture: `cargo run -- --screenshot out.png --frames 60`
- CLI view override: `cargo run -- --view x,z,yaw,pitch[,height]`

## Architecture
- `src/main.rs`: Application entrypoint, CLI argument parser, Bevy plugin setup, and main update loop.
- `src/camera.rs`: Player camera rig (position, yaw, pitch, velocity, walking/flying physics, collision with terrain).
- `src/render/`: Rendering layers including materials, shaders (`forest.wesl`), sky, sun, wind sway, HUD, and visibility streaming.
- `src/world/`: Heightmap generation, procedural biome fields, dense tree placement (`forest.rs`), impostor and ground cover meshes, and GI baking.
