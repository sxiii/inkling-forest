// Prepass / shadow pass for the forest material: alpha-tested foliage cards
// and the same distance dithering as the main pass, so shadows, depth and
// SSAO match the visible leaves.

import bevy_pbr::prepass::io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;

@group(constants::MATERIAL_BIND_GROUP) @binding(8) var atlas: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var atlas_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<uniform> lod: vec4<f32>;

const BAYER: array<f32, 16> = array<f32, 16>(
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

fn bayer(frag: vec2<f32>) -> f32 {
    let c = vec2<u32>(floor(frag)) % 4u;
    return (BAYER[c.y * 4u + c.x] + 0.5) / 16.0;
}

fn clip(in: VertexOutput) {
    var kind = 6u;
    @if(VERTEX_UVS_B) {
        kind = u32(round(in.uv_b.x));
    }
    var a = 1.0;
    @if(VERTEX_UVS_A) {
        let duvx = dpdx(in.uv);
        let duvy = dpdy(in.uv);
        if (kind == 0u || kind == 4u || kind == 5u) {
            a = textureSampleGrad(atlas, atlas_sampler, in.uv, duvx, duvy).a;
        }
    }
    // directional shadow views are orthographic: no camera-distance fades there
    let shadow_view = view.clip_from_view[3][3] == 1.0;
    var dist = distance(in.world_position.xyz, view.world_position);
    if (shadow_view) {
        dist = 0.0;
    }
    if ((kind == 0u || kind == 4u || kind == 5u) && a < 0.5) {
        discard;
    }
    if (kind == 4u && 1.0 - smoothstep(lod.z, lod.w, dist) < bayer(in.position.xy)) {
        discard;
    }
    if (kind == 5u && smoothstep(lod.x, lod.y, dist) < bayer(in.position.xy)) {
        discard;
    }
    @if(VISIBILITY_RANGE_DITHER) {
        let d = in.visibility_range_dither;
        if (d != 0 && !shadow_view) {
            if (d <= -16 || d >= 16) { discard; }
            let t = i32(bayer(in.position.xy) * 16.0);
            if ((d >= 0 && d + t >= 16) || (d < 0 && 1 + d + t <= 0)) { discard; }
        }
    }
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    var out: FragmentOutput;
    clip(in);
    @if(NORMAL_PREPASS)
    out.normal = vec4<f32>(normalize(in.world_normal) * 0.5 + vec3<f32>(0.5), 1.0);
    return out;
}

@if(!PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    clip(in);
}
