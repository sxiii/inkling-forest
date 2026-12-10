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
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var<uniform> water_time: vec4<f32>;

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

fn snow_region(p: vec2<f32>) -> f32 {
    let d = distance(p, vec2<f32>(620.0, 980.0));
    return 1.0 - smoothstep(480.0, 850.0, d);
}

fn steppe_region(p: vec2<f32>) -> f32 {
    let d = distance(p, vec2<f32>(3470.0, 3450.0));
    return 1.0 - smoothstep(520.0, 920.0, d);
}

fn volcano_region(p: vec2<f32>) -> f32 {
    let d = distance(p, vec2<f32>(850.0, 3480.0));
    return 1.0 - smoothstep(510.0, 900.0, d);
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
// 4 ground-cover card, 5 far impostor card, 6 terrain, 7 water, 8 cave shadow.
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

fn shade_lake(in: VertexOutput) -> vec4<f32> {
    let wp = in.world_position.xyz;
    let time = water_time.x;
    let to_cam = view.world_position - wp;
    let dist = length(to_cam);
    let v = to_cam / max(dist, 1e-4);
    let detail_fade = 1.0 - smoothstep(35.0, 180.0, dist);
    let sun = normalize(sun_direction.xyz);
    let phase_a = dot(wp.xz, vec2<f32>(0.80, 0.60)) * 0.038 + time * 0.31;
    let phase_b = dot(wp.xz, vec2<f32>(-0.42, 0.91)) * 0.071 - time * 0.39;
    let phase_c = dot(wp.xz, vec2<f32>(0.97, -0.24)) * 0.16 + time * 0.62;
    let phase_d = dot(wp.xz, vec2<f32>(0.32, 0.95)) * 0.39 - time * 0.92;
    let dhx = (2.8 * cos(phase_a) * 0.038 * 0.80
        + 1.05 * cos(phase_b) * 0.071 * -0.42
        + 0.38 * cos(phase_c) * 0.16 * 0.97
        + 0.09 * cos(phase_d) * 0.39 * 0.32) * detail_fade;
    let dhz = (2.8 * cos(phase_a) * 0.038 * 0.60
        + 1.05 * cos(phase_b) * 0.071 * 0.91
        - 0.38 * cos(phase_c) * 0.16 * 0.24
        + 0.09 * cos(phase_d) * 0.39 * 0.95) * detail_fade;
    let ripple = sin(phase_a * 2.3 + phase_c * 0.35)
        * sin(phase_b * 1.6 + phase_d * 0.18);
    let n = normalize(vec3<f32>(-dhx, 0.92, -dhz));
    let fresnel = pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 5.0);
    let sky = mix(
        vec3<f32>(0.20, 0.36, 0.48),
        vec3<f32>(0.67, 0.78, 0.86),
        clamp(n.y * 0.7 + 0.3, 0.0, 1.0)
    );
    let reflected_sky = mix(vec3<f32>(0.035, 0.13, 0.18), sky, fresnel);
    let diffuse = 0.12 + 0.48 * max(dot(n, sun), 0.0);
    let reflected_dot = max(dot(reflect(-sun, n), v), 0.0);
    let specular = pow(reflected_dot, 72.0) * sun_direction.w * 0.72
        + pow(reflected_dot, 18.0) * 0.035;
    let shoreline = smoothstep(0.78, 0.93, in.uv_b.y)
        * (1.0 - smoothstep(0.98, 1.0, in.uv_b.y));
    let foam = shoreline * smoothstep(0.18, 0.76, ripple) * 0.32;
    let shallow = smoothstep(0.68, 0.99, in.uv_b.y);
    var water_color = mix(
        vec3<f32>(0.008, 0.055, 0.078),
        vec3<f32>(0.026, 0.17, 0.20),
        0.48 + ripple * 0.17
    );
    water_color = mix(water_color, vec3<f32>(0.055, 0.24, 0.25), shallow * 0.58);
    water_color = mix(water_color, vec3<f32>(0.39, 0.58, 0.59), smoothstep(0.28, 0.82, ripple) * 0.22);
    water_color = mix(water_color, vec3<f32>(0.83, 0.91, 0.90), foam);
    var color = water_color * (diffuse * sun_color.rgb + ambient.rgb * 0.34)
        + reflected_sky * (0.24 + fresnel * 0.84)
        + sun_color.rgb * specular;
    color = mix(color, vec3<f32>(0.88, 0.95, 0.94), foam * 0.62);
    let h = max(min(wp.y, view.world_position.y), 0.0);
    let height_k = mix(1.0, exp(-h * 0.008), 0.65);
    let fog_t = (1.0 - exp(-max(dist - fog_range.x, 0.0) * fog_range.z * height_k)) * fog_range.w;
    let fog_col = mix(fog_color.rgb, sun_color.rgb * 1.25, pow(clamp(dot(-v, sun), 0.0, 1.0), 6.0) * 0.45);
    let alpha = mix(water_time.y, 0.98, foam * 0.78);
    return vec4<f32>(mix(color, fog_col, fog_t), alpha);
}

fn shade_water(in: VertexOutput, kind: u32) -> vec4<f32> {
    let wp = in.world_position.xyz;
    let time = water_time.x;
    let to_cam = view.world_position - wp;
    let dist = length(to_cam);
    let v = to_cam / max(dist, 1e-4);
    let detail_fade = 1.0 - smoothstep(35.0, 180.0, dist);
    let river_surface = kind == 7u && in.uv.y < 4.0;
    let sun = normalize(sun_direction.xyz);
    let warp = fbm2(wp.xz * 0.035 + vec2<f32>(time * 0.018, -time * 0.026));
    let phase_a = dot(wp.xz, vec2<f32>(0.73, 0.41)) * 0.8 + time * 1.10 + (warp - 0.5) * 2.4;
    let phase_b = dot(wp.xz, vec2<f32>(-0.31, 0.89)) * 1.15 - time * 0.76 + (warp - 0.5) * 1.8;
    let phase_c = dot(wp.xz, vec2<f32>(0.92, 0.18)) * 3.2 + time * 1.45;
    let river_dhx = (0.12 * cos(phase_a) * 0.73 * 0.8
        + 0.075 * cos(phase_b) * -0.31 * 1.15
        + 0.022 * cos(phase_c) * 0.92 * 3.2)
        * detail_fade * select(1.0, 0.08, river_surface);
    let river_dhz = (0.12 * cos(phase_a) * 0.41 * 0.8
        + 0.075 * cos(phase_b) * 0.89 * 1.15
        + 0.022 * cos(phase_c) * 0.18 * 3.2)
        * detail_fade * select(1.0, 0.08, river_surface);
    let dhx = river_dhx;
    let dhz = river_dhz;
    let detail_scale = mix(0.075, 0.8, detail_fade);
    let detail = fbm2(wp.xz * detail_scale + vec2<f32>(time * 0.07, -time * 0.11));
    let detail_dx = dpdx(detail) * 0.055 * detail_fade * select(1.0, 0.18, river_surface);
    let detail_dz = dpdy(detail) * 0.055 * detail_fade * select(1.0, 0.18, river_surface);
    var n = normalize(vec3<f32>(-dhx - detail_dx, 0.92, -dhz - detail_dz));
    if (kind == 9u) {
        n = normalize(vec3<f32>(n.x * 0.55, 0.34, n.z * 0.55));
    }

    let fresnel = pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 5.0);
    let sky_reflection = mix(vec3<f32>(0.20, 0.36, 0.48), vec3<f32>(0.67, 0.78, 0.86), clamp(n.y * 0.7 + 0.3, 0.0, 1.0));
    let reflected_sky = mix(vec3<f32>(0.035, 0.13, 0.18), sky_reflection, fresnel);
    let diffuse = 0.12 + 0.48 * max(dot(n, sun), 0.0);
    let reflected = reflect(-sun, n);
    let reflected_dot = max(dot(reflected, v), 0.0);
    let specular = (pow(reflected_dot, 72.0) * sun_direction.w * 0.72
        + pow(reflected_dot, 18.0) * 0.035)
        * select(1.0, 0.18, river_surface);
    let river_phase = in.uv.x * 2.8 - time * 1.15;
    let river_uv = vec2<f32>(
        river_phase,
        in.uv.y * 3.2 + sin(river_phase * 0.7) * 0.22
    );
    let river_flow = fbm2(river_uv);
    let flow_noise = select(
        fbm2(wp.xz * 0.07 + vec2<f32>(time * 0.025, -time * 0.05)),
        river_flow,
        river_surface
    );

    var water_color = vec3<f32>(0.018, 0.095, 0.13);
    var lava_emission = vec3<f32>(0.0);
    var foam = 0.0;
    if (kind == 11u) {
        water_color = vec3<f32>(0.50, 0.72, 0.78);
        foam = 0.78;
    } else if (kind == 12u) {
        let crust = fbm2(wp.xz * 0.13 + vec2<f32>(time * 0.018, -time * 0.04));
        let fissure_noise = fbm2(wp.xz * 0.34 + vec2<f32>(time * 0.026, -time * 0.055));
        let fissures = 1.0 - smoothstep(0.018, 0.075, abs(fissure_noise - 0.5));
        let cooling = smoothstep(0.35, 0.66, crust);
        water_color = mix(vec3<f32>(0.075, 0.008, 0.001), vec3<f32>(0.018, 0.012, 0.010), cooling);
        lava_emission = mix(
            vec3<f32>(0.16, 0.012, 0.001),
            vec3<f32>(3.8, 0.52, 0.018),
            fissures * (0.78 + 0.22 * sin(time * 1.4 + phase_c) * sin(time * 1.4 + phase_c)),
        );
    } else if (kind == 9u) {
        let streaks = fbm2(vec2<f32>(wp.x * 0.75 + time * 0.11, wp.y * 0.38 - time * 1.8));
        let broken = sin(wp.x * 2.4 + time * 2.3 + streaks * 4.0);
        water_color = mix(vec3<f32>(0.10, 0.34, 0.42), vec3<f32>(0.62, 0.78, 0.79), smoothstep(0.28, 0.80, streaks + broken * 0.12));
        foam = smoothstep(0.74, 0.92, streaks) * 0.30;
    } else if (kind == 10u) {
        let churn = fbm2(wp.xz * 0.72 + vec2<f32>(time * 0.34, -time * 0.58))
            + 0.22 * sin(phase_c + detail * 3.0);
        water_color = vec3<f32>(0.18, 0.43, 0.48);
        foam = smoothstep(0.60, 0.84, churn) * 0.68
            * (1.0 - smoothstep(0.78, 1.0, in.uv_b.y));
    } else {
        if river_surface {
            let cross_current = sin(in.uv.y * 8.5 + river_flow * 5.2 - time * 1.9);
            let foam_noise = river_flow + cross_current * 0.16;
            let bank_foam = smoothstep(0.93, 0.99, in.uv_b.y)
                * smoothstep(0.42, 0.64, foam_noise);
            let broken_foam = smoothstep(0.68, 0.88, foam_noise) * 0.22;
            let moving_glints = smoothstep(0.30, 0.82, cross_current * 0.5 + river_flow * 0.5);
            foam = max(bank_foam * 0.94, broken_foam);
            water_color = mix(
                vec3<f32>(0.018, 0.12, 0.16),
                vec3<f32>(0.08, 0.31, 0.35),
                0.24 + river_flow * 0.48
            );
            water_color = mix(water_color, vec3<f32>(0.38, 0.62, 0.63), moving_glints * 0.16);
        } else {
            water_color = mix(water_color, vec3<f32>(0.035, 0.20, 0.25), flow_noise * 0.22);
            let shore = smoothstep(0.72, 0.98, in.uv_b.y);
            let foam_scale = mix(0.055, 0.32, detail_fade);
            let lacy = fbm2(wp.xz * foam_scale + vec2<f32>(time * 0.045, -time * 0.07));
            foam = shore * smoothstep(0.54, 0.78, lacy) * 0.72;
            foam += smoothstep(0.78, 0.93, flow_noise) * 0.045;
            let shallow = smoothstep(0.60, 0.98, in.uv_b.y);
            water_color = mix(water_color, vec3<f32>(0.045, 0.23, 0.26), shallow * 0.62);
        }
    }

    water_color = mix(water_color, vec3<f32>(0.83, 0.91, 0.90), foam);
    var color = water_color * (diffuse * sun_color.rgb + ambient.rgb * 0.34)
        + reflected_sky * (0.24 + fresnel * 0.84)
        + sun_color.rgb * specular;
    if (kind == 12u) {
        color = water_color * (0.25 + diffuse * 0.35) + lava_emission;
    }
    color = mix(color, vec3<f32>(0.88, 0.95, 0.94), foam * select(0.62, 0.92, river_surface));

    let h = max(min(wp.y, view.world_position.y), 0.0);
    let height_k = mix(1.0, exp(-h * 0.008), 0.65);
    let fog_t = (1.0 - exp(-max(dist - fog_range.x, 0.0) * fog_range.z * height_k)) * fog_range.w;
    let fog_col = mix(fog_color.rgb, sun_color.rgb * 1.25, pow(clamp(dot(-v, sun), 0.0, 1.0), 6.0) * 0.45);
    let alpha = select(mix(water_time.y, 0.98, foam * 0.78), 1.0, kind == 12u);
    return vec4<f32>(mix(color, fog_col, fog_t), alpha);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let kind = u32(round(in.uv_b.x));
    if (kind == 13u) {
        return shade_lake(in);
    }
    let duvx = dpdx(in.uv);
    let duvy = dpdy(in.uv);
    var tex = vec4<f32>(1.0);
    if (kind == 0u || kind == 4u || kind == 5u) {
        tex = textureSampleGrad(atlas, atlas_sampler, in.uv, duvx, duvy);
    }
    let wp = in.world_position.xyz;
    let dist = distance(wp, view.world_position);
    let ground_dist = distance(wp.xz, view.world_position.xz);
    let bay = bayer(in.position.xy);

    if ((kind == 0u || kind == 4u || kind == 5u) && tex.a < 0.5) {
        discard;
    }
    if (kind == 4u && 1.0 - smoothstep(lod.z, lod.w, ground_dist) < bay) {
        discard;
    }
    if (kind == 5u && smoothstep(lod.x, lod.y, dist) < bay) {
        discard;
    }
    dither_discard(in);
    if (kind == 7u || kind == 9u || kind == 10u || kind == 11u || kind == 12u || kind == 13u) {
        return shade_water(in, kind);
    }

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
        if (kind == 0u) {
            let snow = snow_region(wp.xz);
            let accumulation = smoothstep(0.08, 0.78, fbm2(wp.xz * 0.14 + wp.y * 0.021));
            let cap = smoothstep(0.10, 0.72, normalize(in.world_normal).y);
            let coverage = snow * cap * (0.50 + accumulation * 0.50);
            s.albedo = mix(s.albedo, vec3<f32>(0.77, 0.83, 0.87), coverage * 0.92);
        }
        if (kind == 4u) {
            let snow = snow_region(wp.xz);
            let snow_noise = fbm2(wp.xz * 0.20 + vec2<f32>(wp.y * 0.12, wp.y * 0.12));
            let snow_cover = snow * smoothstep(0.18, 0.72, snow_noise + 0.28);
            s.albedo = mix(s.albedo, vec3<f32>(0.78, 0.84, 0.88), snow_cover * 0.98);
            let steppe = steppe_region(wp.xz);
            s.albedo = mix(s.albedo, vec3<f32>(0.34, 0.25, 0.11) * (0.8 + 0.35 * tex.g), steppe * 0.95);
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
    } else if (kind == 7u) {
        let ripple = vnoise(wp.xz * 0.075) * 0.16 + vnoise(wp.xz * 0.21) * 0.08;
        s.albedo = in.color.rgb * (0.82 + ripple);
        s.ao = 0.95;
    } else if (kind == 8u) {
        s.albedo = in.color.rgb;
        s.ao = 0.35;
    } else {
        // terrain: open ground colour blended into forest floor under stands
        let density = in.color.a;
        let det = fbm2(wp.xz * 0.055) * 0.5 + fbm2(wp.xz * 0.16) * 0.3 + fbm2(wp.xz * 0.36) * 0.2;
        let fine = vnoise(wp.xz * 1.3) * 0.5 + vnoise(wp.xz * 3.7) * 0.5;
        // Keep broad ground variation independent of camera distance so the
        // terrain never turns into a flat, untextured surface while moving.
        let open = in.color.rgb * (1.0 + (det - 0.44) * 2.5);
        let litter = vec3<f32>(0.16, 0.11, 0.07) * (0.75 + 0.5 * fine);
        let moss = vec3<f32>(0.10, 0.15, 0.05) * (0.8 + 0.4 * det);
        let floor = mix(litter, moss, smoothstep(0.4, 0.65, det));
        let under = smoothstep(0.08, 0.55, density) * (1.0 - smoothstep(0.62, 0.9, 1.0 - normalize(in.world_normal).y + 0.6));
        s.albedo = mix(open, floor, under);
        s.ao = mix(1.0, 0.55, under);
    }
    if (kind == 6u) {
        let snow = snow_region(wp.xz);
        let snow_noise = fbm2(wp.xz * 0.12) * 0.5 + fbm2(wp.xz * 0.47) * 0.5;
        let snow_cover = snow * smoothstep(0.26, 0.66, snow_noise + normalize(in.world_normal).y * 0.30);
        s.albedo = mix(s.albedo, vec3<f32>(0.76, 0.82, 0.85), snow_cover * 0.96);

        let steppe = steppe_region(wp.xz);
        let dry_noise = fbm2(wp.xz * 0.17) * 0.55 + fbm2(wp.xz * 0.59) * 0.45;
        let dry_grass = mix(vec3<f32>(0.27, 0.22, 0.11), vec3<f32>(0.43, 0.34, 0.16), dry_noise);
        s.albedo = mix(s.albedo, dry_grass, steppe * 0.94);

        let volcano = volcano_region(wp.xz);
        let ash = fbm2(wp.xz * 0.16) * 0.55 + fbm2(wp.xz * 0.53) * 0.45;
        let basalt = mix(vec3<f32>(0.025, 0.021, 0.019), vec3<f32>(0.12, 0.085, 0.065), ash);
        s.albedo = mix(s.albedo, basalt, volcano * 0.99);
    }
    if (!front && (kind == 0u || kind == 4u)) {
        s.albedo = s.albedo * 0.92;
    }
    return shade(wp, s, in);
}
