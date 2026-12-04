//! Plain mesh data shared by the terrain, tree, proxy and ground-cover builders.
//!
//! Vertex layout (lifted 1:1 into a Bevy mesh by the render layer):
//!   position, normal,
//!   color   rgba: rgb = linear tint, a = baked ambient occlusion (terrain: forest density)
//!   uv      atlas uv for cards, (around, height) for bark
//!   uv2     x = surface kind (see `kind`), y = free parameter

pub mod kind {
    pub const FOLIAGE: f32 = 0.0;
    pub const BARK: f32 = 1.0;
    pub const BIRCH_BARK: f32 = 2.0;
    pub const ROCK: f32 = 3.0;
    pub const GROUND_CARD: f32 = 4.0;
    pub const PROXY: f32 = 5.0;
    pub const TERRAIN: f32 = 6.0;
}

#[derive(Default, Clone)]
pub struct MeshOut {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub uvs: Vec<[f32; 2]>,
    pub uv2: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

pub type V3 = [f32; 3];

#[inline]
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
pub fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline]
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
#[inline]
pub fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-8);
    mul(a, 1.0 / l)
}
#[inline]
pub fn lerp3(a: V3, b: V3, t: f32) -> V3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Any unit vector perpendicular to `d`.
pub fn perp(d: V3) -> V3 {
    let a = if d[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    norm(cross(d, a))
}

impl MeshOut {
    #[inline]
    pub fn vertex(&mut self, p: V3, n: V3, c: [f32; 4], uv: [f32; 2], uv2: [f32; 2]) -> u32 {
        let i = self.positions.len() as u32;
        self.positions.push(p);
        self.normals.push(n);
        self.colors.push(c);
        self.uvs.push(uv);
        self.uv2.push(uv2);
        i
    }

    pub fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    #[allow(dead_code)]
    pub fn append(&mut self, other: &MeshOut) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.colors.extend_from_slice(&other.colors);
        self.uvs.extend_from_slice(&other.uvs);
        self.uv2.extend_from_slice(&other.uv2);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// Append `other` transformed by yaw rotation + uniform scale + translation.
    #[allow(dead_code)]
    pub fn append_transformed(
        &mut self,
        other: &MeshOut,
        offset: V3,
        yaw: f32,
        scale: f32,
        tint: [f32; 3],
    ) {
        let base = self.positions.len() as u32;
        let (s, c) = yaw.sin_cos();
        let rot = |v: V3| [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c];
        for i in 0..other.positions.len() {
            self.positions
                .push(add(mul(rot(other.positions[i]), scale), offset));
            self.normals.push(rot(other.normals[i]));
            let col = other.colors[i];
            self.colors
                .push([col[0] * tint[0], col[1] * tint[1], col[2] * tint[2], col[3]]);
            self.uvs.push(other.uvs[i]);
            self.uv2.push(other.uv2[i]);
        }
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// A card (quad) centred on `center` spanning `u_axis` (full width) and
    /// `v_axis` (full height, +v = tile bottom). `rect` = atlas (u0, v0, u1, v1).
    /// `normal_fn` gives the shading normal per corner.
    #[allow(clippy::too_many_arguments)]
    pub fn card(
        &mut self,
        center: V3,
        u_axis: V3,
        v_axis: V3,
        rect: [f32; 4],
        color: [f32; 4],
        kind: f32,
        extra: f32,
        normals: [V3; 4],
    ) {
        let hu = mul(u_axis, 0.5);
        let hv = mul(v_axis, 0.5);
        let p = [
            sub(sub(center, hu), hv),
            sub(add(center, hu), hv),
            add(add(center, hu), hv),
            add(sub(center, hu), hv),
        ];
        let uv = [
            [rect[0], rect[1]],
            [rect[2], rect[1]],
            [rect[2], rect[3]],
            [rect[0], rect[3]],
        ];
        let base = self.positions.len() as u32;
        for k in 0..4 {
            self.vertex(p[k], normals[k], color, uv[k], [kind, extra]);
        }
        self.tri(base, base + 1, base + 2);
        self.tri(base, base + 2, base + 3);
    }

    /// Tapered tube along a polyline. `radii[i]` per path point, `colors[i]` per ring.
    #[allow(clippy::too_many_arguments)]
    pub fn tube(
        &mut self,
        path: &[V3],
        radii: &[f32],
        sides: usize,
        color: impl Fn(usize, f32) -> [f32; 4],
        kind: f32,
        v_scale: f32,
        cap: bool,
    ) {
        let n = path.len();
        if n < 2 {
            return;
        }
        let base = self.positions.len() as u32;
        let mut prev_side = perp(norm(sub(path[1], path[0])));
        let mut v_acc = 0.0f32;
        for i in 0..n {
            let dir = if i == 0 {
                norm(sub(path[1], path[0]))
            } else if i == n - 1 {
                norm(sub(path[n - 1], path[n - 2]))
            } else {
                norm(sub(path[i + 1], path[i - 1]))
            };
            if i > 0 {
                v_acc += dot(sub(path[i], path[i - 1]), sub(path[i], path[i - 1])).sqrt();
            }
            // parallel transport the side vector
            let side = norm(sub(prev_side, mul(dir, dot(prev_side, dir))));
            prev_side = side;
            let up = cross(dir, side);
            for k in 0..=sides {
                let a = k as f32 / sides as f32 * std::f32::consts::TAU;
                let (sa, ca) = a.sin_cos();
                let nrm = add(mul(side, ca), mul(up, sa));
                let p = add(path[i], mul(nrm, radii[i]));
                let u = 0.02 + 0.96 * (k as f32 / sides as f32);
                self.vertex(p, nrm, color(i, a), [u, v_acc * v_scale], [kind, radii[i]]);
            }
        }
        let ring = (sides + 1) as u32;
        for i in 0..(n - 1) as u32 {
            for k in 0..sides as u32 {
                let a = base + i * ring + k;
                let b = a + 1;
                let c = a + ring;
                let d = c + 1;
                self.tri(a, c, b);
                self.tri(b, c, d);
            }
        }
        if cap {
            let last = path[n - 1];
            let dir = norm(sub(path[n - 1], path[n - 2]));
            let tip = self.vertex(
                add(last, mul(dir, radii[n - 1])),
                dir,
                color(n - 1, 0.0),
                [0.5, v_acc * v_scale],
                [kind, 0.0],
            );
            let lr = base + (n as u32 - 1) * ring;
            for k in 0..sides as u32 {
                self.tri(lr + k, tip, lr + k + 1);
            }
        }
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}
