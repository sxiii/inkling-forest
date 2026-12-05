// Inkling Forest v2 — unified scene shader.
//
// One fragment entry point for terrain, full trees, voxel trees and far
// proxies. Per-instance data (tree color variation) lives in a single
// ShaderBuffer indexed via the mesh tag:
//   tag 0            -> terrain (mottled albedo)
//   tag 1..N         -> tree i (buffer index tag - 1)
//   tag u32::MAX     -> far proxy (unmottled, color_var 1.0)
//
// Shading model is ported from the v1 WGSL shader, with two changes:
//   1. shadow mapping uses Bevy's native `fetch_directional_shadow`
//      (cascaded PCF) instead of the hand-rolled PCF.
//   2. camera position comes from the view bindings instead of a uniform.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_functions::get_tag;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_view;
import bevy_pbr::render::shadows::fetch_directional_shadow;
@if(SCREEN_SPACE_AMBIENT_OCCLUSION)
import bevy_pbr::render::mesh_view_bindings::screen_space_ambient_occlusion_texture;


@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sun_direction: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> sun_color: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> ambient: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var<uniform> fog_color: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> fog_range: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var<uniform> irradiance: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var irradiance_image: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var irradiance_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var atlas: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var atlas_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<uniform> lod: vec4<f32>;

const BAYER: array<f32, 16> = array<f32, 16>(
    0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

fn bayer(frag: vec2<f32>) -> f32 {
    let c = vec2<u32>(floor(frag)) % 4u;
    return (BAYER[c.y * 4u + c.x] + 0.5) / 16.0;
}



// Value noise + fbm for ground mottling (world-space stable, no shimmer).
fn hash21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var amp = 0.5;
    var freq = 1.0;
    for (var i = 0; i < 3; i++) {
        v += amp * vnoise(p * freq);
        freq *= 2.0;
        amp *= 0.5;
    }
    return v;
}

// Light reaching a point under the canopy: sun flecks through gaps in the
// crowns. The fleck pattern is projected along the sun ray so it stays put on
// trunks and floor alike; crowns (high height fraction) stay sunlit.
fn canopy_light(p: vec3<f32>, frac: f32, cover: f32, sun: vec3<f32>) -> f32 {
    let q = p.xz - sun.xz / max(sun.y, 0.25) * p.y;
    let nz = vnoise(q * 0.42) * 0.5 + vnoise(q * 1.3 + vec2<f32>(17.0, 3.0)) * 0.3 + vnoise(q * 3.1 - vec2<f32>(5.0, 9.0)) * 0.2;
    let fleck = smoothstep(0.60, 0.70, nz);
    let occ = canopy_occ(frac, cover);
    return mix(1.0, 0.06 + 0.94 * fleck, occ);
}

fn canopy_occ(frac: f32, cover: f32) -> f32 {
    return min(cover * 1.35, 0.97) * (1.0 - smoothstep(0.45, 0.92, frac));
}

// Surface kinds (mesh uv_b.x): 0 foliage card, 1 bark, 2 birch bark, 3 rock,
// 4 ground-cover card, 5 far impostor card, 6 terrain.
struct Surface {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    ao: f32,
    foliage: f32,
};

fn shade(world_pos: vec3<f32>, s: Surface, in: VertexOutput) -> vec4<f32> {
    let n = normalize(s.normal);
    let sun = normalize(sun_direction.xyz);
    let sun_int = sun_direction.w;
    let to_cam = view.world_position - world_pos;
    let dist = length(to_cam);
    let v = to_cam / max(dist, 1e-4);

    let view_z = position_world_to_view(world_pos).z;
    let grid_uv = world_pos.xz / 4096.0;
    let gi_s = textureSampleLevel(irradiance_image, irradiance_sampler, grid_uv, 0.0);
    let kind = u32(round(in.uv_b.x));
    var frac = in.uv_b.y;
    if (kind >= 3u) {
        frac = select(0.0, 0.8, kind == 5u);
    }
    let shadow = min(
        fetch_directional_shadow(0u, vec4<f32>(world_pos, 1.0), n, view_z, in.position.xy),
        canopy_light(world_pos, frac, gi_s.a, sun),
    );

    let ndl = dot(n, sun);
    // foliage: wrapped diffuse + light transmitted through leaves/needles
    let wrap = clamp((ndl + 0.45) / 1.45, 0.0, 1.0);
    let diff = mix(max(ndl, 0.0), wrap * 0.85, s.foliage);
    let back = pow(clamp(dot(-v, sun), 0.0, 1.0), 5.0);
    let trans = s.foliage * (0.10 + 0.55 * back) * vec3<f32>(0.95, 1.05, 0.45);

    let gi = gi_s.rgb;
    let sky_t = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    let ground_bounce = vec3<f32>(0.10, 0.11, 0.06);
    let sky_occ = mix(1.0, 0.55, canopy_occ(frac, gi_s.a));
    let amb = (mix(ground_bounce, ambient.rgb * 0.75, sky_t) + gi * irradiance.x) * s.ao * sky_occ;

    let sun_light = sun_int * sun_color.rgb * shadow;
    var color = s.albedo * (sun_light * diff + amb) + s.albedo * trans * sun_light;

    @if(SCREEN_SPACE_AMBIENT_OCCLUSION) {
        let ssao_tex_pos = vec2<i32>(in.position.xy - view.viewport.xy);
        let ssao = textureLoad(screen_space_ambient_occlusion_texture, ssao_tex_pos, 0i).r;
        color = color * (0.45 + 0.55 * ssao);
    }

    // exponential height fog with sun in-scattering
    let h = max(min(world_pos.y, view.world_position.y), 0.0);
    let height_k = mix(1.0, exp(-h * 0.008), 0.65);
    let fog_t = (1.0 - exp(-max(dist - fog_range.x, 0.0) * fog_range.z * height_k)) * fog_range.w;
    let sun_v = pow(clamp(dot(-v, sun), 0.0, 1.0), 6.0);
    let fog_col = mix(fog_color.rgb, sun_color.rgb * 1.25, sun_v * 0.45);
    return vec4<f32>(mix(color, fog_col, fog_t), 1.0);
}

fn dither_discard(in: VertexOutput) {
    @if(VISIBILITY_RANGE_DITHER) {
        let d = in.visibility_range_dither;
        if (d != 0) {
            if (d <= -16 || d >= 16) { discard; }
            let t = i32(bayer(in.position.xy) * 16.0);
            if ((d >= 0 && d + t >= 16) || (d < 0 && 1 + d + t <= 0)) { discard; }
        }
    }
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let kind = u32(round(in.uv_b.x));
    let duvx = dpdx(in.uv);
    let duvy = dpdy(in.uv);
    var tex = vec4<f32>(1.0);
    if (kind == 0u || kind == 4u || kind == 5u) {
        tex = textureSampleGrad(atlas, atlas_sampler, in.uv, duvx, duvy);
    }
    let wp = in.world_position.xyz;
    let dist = distance(wp, view.world_position);
    let bay = bayer(in.position.xy);

    if ((kind == 0u || kind == 4u || kind == 5u) && tex.a < 0.5) {
        discard;
    }
    if (kind == 4u && 1.0 - smoothstep(lod.z, lod.w, dist) < bay) {
        discard;
    }
    if (kind == 5u && smoothstep(lod.x, lod.y, dist) < bay) {
        discard;
    }
    dither_discard(in);

    let tag = get_tag(in.instance_index);
    var tint = 1.0;
    if (tag != 0u) {
        tint = f32(tag) / 1000.0;
    }

    var s: Surface;
    s.normal = in.world_normal;
    s.ao = in.color.a;
    s.foliage = 0.0;
    let detail_fade = 1.0 - smoothstep(60.0, 400.0, dist);

    if (kind == 0u || kind == 4u || kind == 5u) {
        // atlas is authored in sRGB; slight saturation lift for living foliage
        s.albedo = tex.rgb * in.color.rgb * tint;
        s.foliage = select(1.0, 0.85, kind == 5u);
        if (kind == 4u) {
            s.foliage = 0.7;
        }
        if (kind == 5u) {
            s.ao = 0.85;
        }
    } else if (kind == 1u) {
        // conifer bark: vertical furrows, plates, lichen
        let u = in.uv.x * 6.2832;
        let p = vec2<f32>(in.uv.x * 9.0, in.uv.y * 1.3);
        let furrow = fbm2(p) * 0.65 + vnoise(vec2<f32>(in.uv.x * 30.0, in.uv.y * 4.0)) * 0.35;
        let plates = smoothstep(0.35, 0.62, furrow);
        let base = vec3<f32>(0.30, 0.25, 0.21) * in.color.rgb;
        var alb = base * mix(0.45, 1.15, mix(0.7, plates, detail_fade));
        let lichen = smoothstep(0.70, 0.80, fbm2(vec2<f32>(in.uv.x * 5.0 + 3.0, in.uv.y * 0.9))) * (1.0 - smoothstep(2.0, 6.0, wp.y - (wp.y - in.uv.y)));
        alb = mix(alb, vec3<f32>(0.34, 0.38, 0.27), lichen * 0.6 * detail_fade);
        s.albedo = alb * tint;
        let _u = u;
    } else if (kind == 2u) {
        // silver birch: white bark with horizontal dark lenticels, dark fissured base
        let lent = vnoise(vec2<f32>(in.uv.x * 7.0, in.uv.y * 14.0));
        let streak = smoothstep(0.74, 0.86, lent) * smoothstep(0.3, 0.7, vnoise(vec2<f32>(in.uv.x * 2.0, in.uv.y * 3.0)));
        let base = vec3<f32>(0.80, 0.78, 0.73) * in.color.rgb;
        var alb = mix(base, vec3<f32>(0.08, 0.07, 0.06), streak * 0.85 * (0.4 + 0.6 * detail_fade));
        alb = alb * (0.88 + 0.12 * vnoise(vec2<f32>(in.uv.x * 20.0, in.uv.y * 2.0)));
        s.albedo = alb;
    } else if (kind == 3u) {
        let n = normalize(in.world_normal);
        let g = fbm2(wp.xz * 1.7 + wp.y) * 0.6 + 0.4 * vnoise(wp.xy * 4.0);
        var alb = in.color.rgb * (0.7 + 0.6 * g);
        let moss = smoothstep(0.45, 0.85, n.y) * smoothstep(0.35, 0.6, fbm2(wp.xz * 0.9));
        alb = mix(alb, vec3<f32>(0.12, 0.19, 0.06), moss);
        s.albedo = alb;
    } else {
        // terrain: open ground colour blended into forest floor under stands
        let density = in.color.a;
        let det = fbm2(wp.xz * 0.055) * 0.5 + fbm2(wp.xz * 0.16) * 0.3 + fbm2(wp.xz * 0.36) * 0.2;
        let fine = vnoise(wp.xz * 1.3) * 0.5 + vnoise(wp.xz * 3.7) * 0.5;
        // Keep the terrain's procedural surface detail readable while
        // traversing the world; fade it only at long range to limit shimmer.
        let fade = 1.0 - smoothstep(450.0, 1800.0, dist);
        let open = in.color.rgb * (1.0 + fade * (det - 0.44) * 2.5);
        let litter = vec3<f32>(0.16, 0.11, 0.07) * (0.75 + 0.5 * mix(0.5, fine, fade));
        let moss = vec3<f32>(0.10, 0.15, 0.05) * (0.8 + 0.4 * det);
        let floor = mix(litter, moss, smoothstep(0.4, 0.65, det));
        let under = smoothstep(0.08, 0.55, density) * (1.0 - smoothstep(0.62, 0.9, 1.0 - normalize(in.world_normal).y + 0.6));
        s.albedo = mix(open, floor, under);
        s.ao = mix(1.0, 0.55, under);
    }
    if (!front && (kind == 0u || kind == 4u)) {
        s.albedo = s.albedo * 0.92;
    }
    return shade(wp, s, in);
}
