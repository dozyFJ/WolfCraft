//! Props: standing objects that are not cubes (cars, barrels, lamp posts, trees, containers…).
//!
//! A prop is a small model built from smooth parts (cylinders, spheres, slanted boxes) drawn in
//! the coloured-vertex model pass. It has a footprint in whole cells; the game stamps invisible
//! solid `Collider` blocks there so players, bots and bullets treat it as a solid object.
//!
//! Local prop coordinates: x is the cell axis `di`, z is `dj`, y is up. A cell `n` spans
//! `n-0.5 .. n+0.5`, the floor is y = 0 (the bottom of the anchor cell).

use crate::renderer::model::ModelVertex;
use glam::{DVec3, Vec3};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropKind {
    Barrel,
    Lamp,
    Tree,
    Bush,
    Car,
    Sandbags,
    Container,
    Tank,
    Cone,
    /// A model loaded from an OBJ file (see `objmodel`).
    Obj(u16),
}

impl PropKind {
    pub const ALL: [PropKind; 9] = [PropKind::Barrel, PropKind::Lamp, PropKind::Tree, PropKind::Bush, PropKind::Car, PropKind::Sandbags, PropKind::Container, PropKind::Tank, PropKind::Cone];

    /// Cells the prop blocks, as inclusive ranges `(x0, x1, z0, z1, height)` at yaw 0.
    fn bounds(self) -> (i32, i32, i32, i32, i32) {
        match self {
            PropKind::Barrel => (0, 0, 0, 0, 1),
            PropKind::Lamp => (0, 0, 0, 0, 0),
            PropKind::Tree => (0, 0, 0, 0, 3),
            PropKind::Bush => (0, 0, 0, 0, 1),
            PropKind::Car => (0, 1, -1, 2, 1),
            PropKind::Sandbags => (-1, 1, 0, 0, 1),
            PropKind::Container => (0, 1, -2, 2, 2),
            PropKind::Tank => (0, 1, -1, 1, 2),
            PropKind::Cone => (0, 0, 0, 0, 0),
            PropKind::Obj(id) => crate::objmodel::cells(id),
        }
    }

    /// Cells (di, dj, dk) relative to the anchor that the prop occupies, for a yaw in quarter turns.
    pub fn footprint(self, yaw: u8) -> Vec<(i32, i32, i32)> {
        let (x0, x1, z0, z1, h) = self.bounds();
        let mut v = Vec::new();
        for x in x0..=x1 {
            for z in z0..=z1 {
                let (rx, rz) = rot_cell(x, z, yaw);
                for y in 0..h {
                    // A car's cabin is narrower than its body: only the middle cells reach higher.
                    v.push((rx, rz, y));
                }
            }
        }
        v
    }

    /// How far (blocks) from the anchor the prop can be seen from; smaller things pop out sooner.
    pub fn view_distance(self) -> f64 {
        match self {
            PropKind::Cone | PropKind::Barrel | PropKind::Bush => 70.0,
            PropKind::Obj(id) => if crate::objmodel::cells(id).4 <= 1 { 70.0 } else { 140.0 },
            _ => 140.0,
        }
    }
}

fn rot_cell(x: i32, z: i32, yaw: u8) -> (i32, i32) {
    match yaw % 4 {
        0 => (x, z),
        1 => (-z, x),
        2 => (-x, -z),
        _ => (z, -x),
    }
}

/// A prop standing in the world.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub kind: PropKind,
    /// Floor point under the anchor cell (world space).
    pub base: DVec3,
    /// World directions of +di and +dj, and up (unit vectors).
    pub a: DVec3,
    pub b: DVec3,
    pub up: DVec3,
    /// Quarter turns.
    pub yaw: u8,
    /// Slight colour change so a row of the same prop does not look cloned.
    pub tint: u8,
}

// ---------------------------------------------------------------------------------------------
// Mesh building
// ---------------------------------------------------------------------------------------------

struct Mesh {
    v: Vec<ModelVertex>,
}

type P = [f32; 3];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: P) -> P {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l < 1e-6 { [0.0, 1.0, 0.0] } else { [a[0] / l, a[1] / l, a[2] / l] }
}
fn shade(c: [f32; 3], k: f32) -> [f32; 3] {
    [(c[0] * k).clamp(0.0, 1.0), (c[1] * k).clamp(0.0, 1.0), (c[2] * k).clamp(0.0, 1.0)]
}

impl Mesh {
    fn vert(&mut self, p: P, n: P, color: [f32; 3], tex: f32) {
        self.v.push(ModelVertex { pos: p, normal: n, color, uv: [0.0, 0.0], tex });
    }

    /// Two triangles with smooth per-corner normals.
    fn quad_n(&mut self, p: [P; 4], n: [P; 4], color: [f32; 3], tex: f32) {
        for i in [0, 1, 2, 0, 2, 3] {
            self.vert(p[i], n[i], color, tex);
        }
    }

    /// Hexahedron from 8 corners: bottom (-x-z, +x-z, +x+z, -x+z) then the same four on top.
    /// Corners may be moved to slant faces (hoods, windscreens).
    fn hex(&mut self, c: [P; 8], color: [f32; 3]) {
        let mut cen = [0.0f32; 3];
        for p in &c {
            for k in 0..3 {
                cen[k] += p[k] / 8.0;
            }
        }
        let faces: [([usize; 4], f32); 6] = [([0, 1, 2, 3], 0.6), ([4, 5, 6, 7], 1.0), ([0, 1, 5, 4], 0.9), ([3, 2, 6, 7], 0.9), ([0, 3, 7, 4], 0.82), ([1, 2, 6, 5], 0.82)];
        for (i, k) in faces {
            let q = [c[i[0]], c[i[1]], c[i[2]], c[i[3]]];
            let mut n = norm(cross(sub(q[1], q[0]), sub(q[3], q[0])));
            let mid = [(q[0][0] + q[2][0]) * 0.5, (q[0][1] + q[2][1]) * 0.5, (q[0][2] + q[2][2]) * 0.5];
            let out = sub(mid, cen);
            if n[0] * out[0] + n[1] * out[1] + n[2] * out[2] < 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            self.quad_n(q, [n; 4], shade(color, k), 0.0);
        }
    }

    fn bx(&mut self, lo: P, hi: P, color: [f32; 3]) {
        self.hex(
            [
                [lo[0], lo[1], lo[2]],
                [hi[0], lo[1], lo[2]],
                [hi[0], lo[1], hi[2]],
                [lo[0], lo[1], hi[2]],
                [lo[0], hi[1], lo[2]],
                [hi[0], hi[1], lo[2]],
                [hi[0], hi[1], hi[2]],
                [lo[0], hi[1], hi[2]],
            ],
            color,
        );
    }

    /// Vertical frustum (cylinder when r0 == r1) with smooth sides and flat caps.
    fn frustum(&mut self, c: [f32; 2], y0: f32, y1: f32, r0: f32, r1: f32, sides: usize, color: [f32; 3], tex: f32) {
        let pt = |i: usize, y: f32, r: f32| {
            let a = TAU * i as f32 / sides as f32;
            [c[0] + a.cos() * r, y, c[1] + a.sin() * r]
        };
        let slope = (r0 - r1) / (y1 - y0).max(1e-3);
        for i in 0..sides {
            let j = i + 1;
            let n = |k: usize| {
                let a = TAU * k as f32 / sides as f32;
                norm([a.cos(), slope, a.sin()])
            };
            // Counter-clockwise seen from outside.
            self.quad_n([pt(j, y0, r0), pt(i, y0, r0), pt(i, y1, r1), pt(j, y1, r1)], [n(j), n(i), n(i), n(j)], color, tex);
            if r1 > 0.0 {
                self.vert([c[0], y1, c[1]], [0.0, 1.0, 0.0], color, tex);
                self.vert(pt(j, y1, r1), [0.0, 1.0, 0.0], color, tex);
                self.vert(pt(i, y1, r1), [0.0, 1.0, 0.0], color, tex);
            }
            if r0 > 0.0 {
                let bot = [c[0], y0, c[1]];
                self.vert(bot, [0.0, -1.0, 0.0], shade(color, 0.6), tex);
                self.vert(pt(i, y0, r0), [0.0, -1.0, 0.0], shade(color, 0.6), tex);
                self.vert(pt(j, y0, r0), [0.0, -1.0, 0.0], shade(color, 0.6), tex);
            }
        }
    }

    /// Cylinder lying along an axis (0 = x, 2 = z) — wheels, tanks.
    fn roller(&mut self, axis: usize, centre: P, len: f32, r: f32, sides: usize, color: [f32; 3]) {
        // Build upright around the origin and swap axes into place.
        let mut tmp = Mesh { v: Vec::new() };
        tmp.frustum([0.0, 0.0], -len * 0.5, len * 0.5, r, r, sides, color, 0.0);
        for mut vtx in tmp.v {
            let map = |p: P| -> P {
                // upright (x, y, z): y is the axis
                match axis {
                    0 => [p[1], p[0], p[2]],
                    _ => [p[0], p[2], p[1]],
                }
            };
            let mut p = map(vtx.pos);
            let n = map(vtx.normal);
            p = [p[0] + centre[0], p[1] + centre[1], p[2] + centre[2]];
            vtx.pos = p;
            vtx.normal = n;
            self.v.push(vtx);
        }
    }

    /// Ellipsoid, smooth shaded.
    fn blob(&mut self, c: P, r: P, lat: usize, lon: usize, color: [f32; 3], tint: f32) {
        let pt = |i: usize, j: usize| {
            let th = std::f32::consts::PI * i as f32 / lat as f32;
            let ph = TAU * j as f32 / lon as f32;
            let d = [th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin()];
            ([c[0] + d[0] * r[0], c[1] + d[1] * r[1], c[2] + d[2] * r[2]], norm([d[0] / r[0], d[1] / r[1], d[2] / r[2]]))
        };
        for i in 0..lat {
            for j in 0..lon {
                let (p00, n00) = pt(i, j);
                let (p01, n01) = pt(i, j + 1);
                let (p10, n10) = pt(i + 1, j);
                let (p11, n11) = pt(i + 1, j + 1);
                // Two leaf tones so the crown is not one flat blob.
                let col = shade(color, tint * (0.9 + 0.2 * (((i * 7 + j * 3) % 5) as f32 / 4.0)));
                self.quad_n([p00, p01, p11, p10], [n00, n01, n11, n10], col, 0.0);
            }
        }
    }
}

const STEEL: [f32; 3] = [0.30, 0.32, 0.35];
const RUBBER: [f32; 3] = [0.08, 0.08, 0.09];
const GLASS: [f32; 3] = [0.20, 0.30, 0.38];

fn tinted(c: [f32; 3], tint: u8) -> [f32; 3] {
    shade(c, 0.88 + 0.06 * (tint % 4) as f32)
}

/// The model of one prop kind, in local prop coordinates (yaw 0).
fn build_local(kind: PropKind, tint: u8) -> Vec<ModelVertex> {
    let mut m = Mesh { v: Vec::new() };
    match kind {
        PropKind::Barrel => {
            let col = tinted([[0.70, 0.16, 0.12], [0.16, 0.36, 0.62], [0.30, 0.45, 0.20], [0.78, 0.55, 0.12]][(tint % 4) as usize], 3);
            m.frustum([0.0, 0.0], 0.0, 0.92, 0.36, 0.36, 14, col, 0.0);
            for y in [0.18, 0.46, 0.74] {
                m.frustum([0.0, 0.0], y, y + 0.06, 0.375, 0.375, 14, shade(col, 0.7), 0.0);
            }
            m.frustum([0.0, 0.0], 0.92, 0.95, 0.3, 0.3, 14, [0.2, 0.2, 0.22], 0.0);
        }
        PropKind::Obj(id) => {
            if let Some(model) = crate::objmodel::get(id) {
                m.v.extend(model.verts.iter().map(|v| ModelVertex { color: tinted(v.color, tint), ..*v }));
            }
        }
        PropKind::Cone => {
            m.bx([-0.3, 0.0, -0.3], [0.3, 0.05, 0.3], [0.12, 0.12, 0.12]);
            m.frustum([0.0, 0.0], 0.05, 0.62, 0.22, 0.04, 10, [0.95, 0.42, 0.08], 0.0);
            m.frustum([0.0, 0.0], 0.28, 0.38, 0.14, 0.12, 10, [0.95, 0.95, 0.92], 0.0);
        }
        PropKind::Lamp => {
            m.frustum([0.0, 0.0], 0.0, 0.25, 0.16, 0.12, 10, STEEL, 0.0);
            m.frustum([0.0, 0.0], 0.25, 5.2, 0.08, 0.06, 10, [0.24, 0.27, 0.30], 0.0);
            m.bx([-0.05, 5.1, -0.05], [0.9, 5.2, 0.05], [0.24, 0.27, 0.30]);
            m.bx([0.55, 4.98, -0.14], [1.05, 5.1, 0.14], [0.2, 0.22, 0.25]);
            let glow = m.v.len();
            m.bx([0.6, 4.94, -0.1], [1.0, 4.98, 0.1], [1.0, 0.92, 0.62]);
            for v in &mut m.v[glow..] {
                v.tex = 3.0;
            }
        }
        PropKind::Tree => {
            let bark = tinted([0.30, 0.20, 0.12], tint);
            m.frustum([0.0, 0.0], 0.0, 1.0, 0.30, 0.22, 9, bark, 0.0);
            m.frustum([0.0, 0.0], 1.0, 3.4, 0.22, 0.12, 9, bark, 0.0);
            let leaf = tinted([0.20, 0.44, 0.16], tint + 1);
            m.blob([0.0, 3.5, 0.0], [1.7, 1.25, 1.7], 6, 12, leaf, 1.0);
            m.blob([0.9, 3.0, 0.3], [1.15, 0.95, 1.15], 5, 10, leaf, 0.92);
            m.blob([-0.7, 3.1, -0.5], [1.2, 1.0, 1.2], 5, 10, leaf, 1.06);
            m.blob([0.1, 4.4, -0.1], [1.1, 0.9, 1.1], 5, 10, leaf, 1.1);
        }
        PropKind::Bush => {
            let leaf = tinted([0.22, 0.46, 0.18], tint);
            m.blob([0.0, 0.47, 0.0], [0.62, 0.46, 0.62], 5, 10, leaf, 1.0);
            m.blob([0.25, 0.36, 0.2], [0.42, 0.34, 0.42], 4, 8, leaf, 0.9);
        }
        PropKind::Sandbags => {
            let sand = tinted([0.66, 0.58, 0.40], tint);
            for (i, x) in [-1.0f32, -0.33, 0.33, 1.0].iter().enumerate() {
                let _ = i;
                m.blob([*x, 0.2, 0.0], [0.4, 0.2, 0.36], 4, 8, sand, 1.0);
            }
            for x in [-0.66f32, 0.0, 0.66] {
                m.blob([x, 0.58, 0.0], [0.4, 0.2, 0.36], 4, 8, sand, 0.94);
            }
            m.blob([-0.3, 0.92, 0.0], [0.4, 0.2, 0.36], 4, 8, sand, 1.05);
            m.blob([0.36, 0.92, 0.0], [0.4, 0.2, 0.36], 4, 8, sand, 0.98);
        }
        PropKind::Container => {
            let col = tinted([[0.62, 0.22, 0.16], [0.18, 0.34, 0.56], [0.22, 0.46, 0.30], [0.70, 0.52, 0.16]][(tint % 4) as usize], 3);
            // x 0..1 cells => -0.5..1.5, z -2..2 cells => -2.5..2.5, 2 cells high.
            m.bx([-0.46, 0.12, -2.46], [1.46, 2.1, 2.46], col);
            m.bx([-0.5, 0.0, -2.5], [1.5, 0.12, 2.5], [0.16, 0.16, 0.17]);
            for k in 0..14 {
                let z = -2.3 + k as f32 * 0.35;
                m.bx([-0.52, 0.16, z], [-0.46, 2.06, z + 0.12], shade(col, 0.8));
                m.bx([1.46, 0.16, z], [1.52, 2.06, z + 0.12], shade(col, 0.8));
            }
            m.bx([-0.5, 2.1, -2.5], [1.5, 2.18, 2.5], shade(col, 0.7));
        }
        PropKind::Tank => {
            let col = tinted([0.74, 0.74, 0.70], 3);
            // Horizontal tank on a cradle: x 0..1 => -0.5..1.5, z -1..1 => -1.5..1.5.
            m.roller(2, [0.5, 1.15, 0.0], 2.6, 0.95, 18, col);
            for z in [-0.9f32, 0.9] {
                m.bx([-0.35, 0.0, z - 0.1], [1.35, 0.55, z + 0.1], STEEL);
            }
            m.frustum([0.5, -0.3], 2.0, 2.3, 0.28, 0.28, 10, STEEL, 0.0);
            m.bx([0.2, 0.0, 1.3], [0.8, 0.05, 1.5], [0.2, 0.2, 0.2]);
        }
        PropKind::Car => {
            let body = tinted([[0.62, 0.12, 0.12], [0.14, 0.26, 0.48], [0.82, 0.82, 0.80], [0.16, 0.16, 0.17]][(tint % 4) as usize], 3);
            // Body: x -0.5..1.5 (width 2), z -1.5..2.5 (length 4). The nose points +z.
            let (x0, x1, z0, z1) = (-0.42f32, 1.42f32, -1.5f32, 2.5f32);
            // Lower body with a slightly lower, sloped nose and tail.
            m.hex(
                [[x0, 0.32, z0 + 0.1], [x1, 0.32, z0 + 0.1], [x1, 0.32, z1 - 0.1], [x0, 0.32, z1 - 0.1], [x0, 0.95, z0], [x1, 0.95, z0], [x1, 0.85, z1], [x0, 0.85, z1]],
                body,
            );
            // Cabin with raked windscreen and rear window.
            m.hex(
                [[x0 + 0.06, 0.95, -0.85], [x1 - 0.06, 0.95, -0.85], [x1 - 0.06, 0.95, 1.55], [x0 + 0.06, 0.95, 1.55], [x0 + 0.16, 1.55, -0.3], [x1 - 0.16, 1.55, -0.3], [x1 - 0.16, 1.55, 0.75], [x0 + 0.16, 1.55, 0.75]],
                GLASS,
            );
            // Roof panel over the glass.
            m.bx([x0 + 0.14, 1.52, -0.32], [x1 - 0.14, 1.60, 0.77], shade(body, 1.05));
            // Pillars.
            for x in [x0 + 0.08, x1 - 0.08] {
                m.bx([x - 0.04, 0.95, -0.2], [x + 0.04, 1.52, -0.12], body);
            }
            // Bumpers, lights.
            m.bx([x0, 0.3, z0 - 0.06], [x1, 0.55, z0 + 0.08], [0.22, 0.22, 0.24]);
            m.bx([x0, 0.3, z1 - 0.08], [x1, 0.55, z1 + 0.06], [0.22, 0.22, 0.24]);
            let glow = m.v.len();
            m.bx([x0 + 0.1, 0.62, z1 - 0.02], [x0 + 0.4, 0.74, z1 + 0.04], [1.0, 0.95, 0.75]);
            m.bx([x1 - 0.4, 0.62, z1 - 0.02], [x1 - 0.1, 0.74, z1 + 0.04], [1.0, 0.95, 0.75]);
            for v in &mut m.v[glow..] {
                v.tex = 3.0;
            }
            m.bx([x0 + 0.1, 0.62, z0 - 0.04], [x0 + 0.4, 0.74, z0 + 0.02], [0.8, 0.08, 0.06]);
            m.bx([x1 - 0.4, 0.62, z0 - 0.04], [x1 - 0.1, 0.74, z0 + 0.02], [0.8, 0.08, 0.06]);
            // Wheels.
            for (x, z) in [(x0 - 0.02, -0.7f32), (x0 - 0.02, 1.7), (x1 + 0.02, -0.7), (x1 + 0.02, 1.7)] {
                m.roller(0, [x, 0.34, z], 0.26, 0.34, 12, RUBBER);
                m.roller(0, [x + if x < 0.5 { -0.04 } else { 0.04 }, 0.34, z], 0.2, 0.17, 8, [0.62, 0.64, 0.68]);
            }
        }
    }
    fix_winding(&mut m.v);
    m.v
}

/// Makes every triangle wind counter-clockwise seen from the side its normals point to.
fn fix_winding(v: &mut [ModelVertex]) {
    for t in v.chunks_exact_mut(3) {
        let g = cross(sub(t[1].pos, t[0].pos), sub(t[2].pos, t[0].pos));
        let n = [t[0].normal[0] + t[1].normal[0] + t[2].normal[0], t[0].normal[1] + t[1].normal[1] + t[2].normal[1], t[0].normal[2] + t[1].normal[2] + t[2].normal[2]];
        if g[0] * n[0] + g[1] * n[1] + g[2] * n[2] < 0.0 {
            t.swap(1, 2);
        }
    }
}

/// Turns props into model vertices relative to `camera`. Props farther than their view distance
/// are skipped.
pub fn build_props(props: &[Prop], camera: DVec3) -> Vec<ModelVertex> {
    use std::collections::HashMap;
    let mut cache: HashMap<(PropKind, u8), Vec<ModelVertex>> = HashMap::new();
    let mut out = Vec::new();
    for p in props {
        let d = p.base - camera;
        if d.length() > p.kind.view_distance() {
            continue;
        }
        let local = cache.entry((p.kind, p.tint % 4)).or_insert_with(|| build_local(p.kind, p.tint));
        let q = p.yaw % 4;
        let rot = |x: f32, z: f32| match q {
            0 => (x, z),
            1 => (-z, x),
            2 => (-x, -z),
            _ => (z, -x),
        };
        out.reserve(local.len());
        for v in local.iter() {
            let (x, z) = rot(v.pos[0], v.pos[2]);
            let w = d + p.a * x as f64 + p.up * v.pos[1] as f64 + p.b * z as f64;
            let (nx, nz) = rot(v.normal[0], v.normal[2]);
            let n = p.a * nx as f64 + p.up * v.normal[1] as f64 + p.b * nz as f64;
            out.push(ModelVertex { pos: w.as_vec3().to_array(), normal: n.as_vec3().normalize_or_zero().to_array(), ..*v });
        }
    }
    let _ = Vec3::ZERO;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_prop_has_a_mesh_with_finite_unit_normals() {
        for k in PropKind::ALL {
            let m = build_local(k, 0);
            assert!(m.len() >= 36, "{k:?} too small: {}", m.len());
            for v in &m {
                assert!(v.pos.iter().chain(v.normal.iter()).all(|x| x.is_finite()), "{k:?}");
                let l = (v.normal[0].powi(2) + v.normal[1].powi(2) + v.normal[2].powi(2)).sqrt();
                assert!((l - 1.0).abs() < 1e-3, "{k:?} normal length {l}");
            }
        }
    }

    #[test]
    fn models_stay_inside_their_footprint() {
        for k in PropKind::ALL {
            let (x0, x1, z0, z1, _) = k.bounds();
            let m = build_local(k, 1);
            let slack = 0.2; // mirrors, bumpers
            for v in &m {
                if matches!(k, PropKind::Tree | PropKind::Lamp) {
                    continue; // crowns overhang the trunk cell on purpose
                }
                assert!(v.pos[0] >= x0 as f32 - 0.5 - slack && v.pos[0] <= x1 as f32 + 0.5 + slack, "{k:?} x {}", v.pos[0]);
                assert!(v.pos[2] >= z0 as f32 - 0.5 - slack && v.pos[2] <= z1 as f32 + 0.5 + slack, "{k:?} z {}", v.pos[2]);
                assert!(v.pos[1] >= -0.01, "{k:?} below the floor");
            }
        }
    }

    #[test]
    fn footprint_turns_with_yaw_and_keeps_its_size() {
        for k in PropKind::ALL {
            let n = k.footprint(0).len();
            for y in 1..4 {
                let f = k.footprint(y);
                assert_eq!(f.len(), n);
                let mut s = f.clone();
                s.sort();
                s.dedup();
                assert_eq!(s.len(), n, "{k:?} duplicate cells at yaw {y}");
            }
        }
        // A car is 4 long along z at yaw 0 and along x after a quarter turn.
        let c0 = PropKind::Car.footprint(0);
        let zs: Vec<_> = c0.iter().map(|c| c.1).collect();
        assert_eq!(zs.iter().max().unwrap() - zs.iter().min().unwrap(), 3);
        let c1 = PropKind::Car.footprint(1);
        let xs: Vec<_> = c1.iter().map(|c| c.0).collect();
        assert_eq!(xs.iter().max().unwrap() - xs.iter().min().unwrap(), 3);
    }

    #[test]
    fn build_props_places_and_culls() {
        let p = Prop { kind: PropKind::Barrel, base: DVec3::new(10.0, 0.0, 0.0), a: DVec3::X, b: DVec3::Z, up: DVec3::Y, yaw: 1, tint: 0 };
        let near = build_props(&[p], DVec3::ZERO);
        assert!(!near.is_empty());
        assert!(near.iter().all(|v| v.pos[0] > 9.0 && v.pos[0] < 11.0));
        assert!(build_props(&[p], DVec3::new(500.0, 0.0, 0.0)).is_empty());
    }
}
