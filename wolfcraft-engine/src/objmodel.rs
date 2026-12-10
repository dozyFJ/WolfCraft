//! Wavefront OBJ models (low-poly props): parsing, colours from `.mtl` and a registry the props
//! use. Faces become flat-shaded triangles (or smooth ones when the file carries normals), and
//! the model is placed on the floor and centred on its footprint cells.
//!
//! Supported: `v`, `vn`, `f` (any polygon, `v`, `v/vt`, `v//vn`, `v/vt/vn`, negative indices),
//! `usemtl`, `mtllib` (the colour `Kd`; `d`/`Tr` below 0.5 is drawn glassy-dark), and the
//! comment `# wolfcraft-scale <factor>` to resize a model.

use crate::renderer::model::ModelVertex;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// A parsed model, ready to be drawn in the model pass.
#[derive(Clone, Debug)]
pub struct ObjModel {
    pub name: String,
    /// Triangles in prop coordinates: floor at y = 0, x/z centred on the footprint cells.
    pub verts: Vec<ModelVertex>,
    /// Footprint in cells, inclusive: (x0, x1, z0, z1) and the height in cells.
    pub cells: (i32, i32, i32, i32, i32),
}

const DEFAULT_COLOR: [f32; 3] = [0.62, 0.62, 0.64];

fn parse_mtl(src: &str) -> HashMap<String, [f32; 3]> {
    let mut m = HashMap::new();
    let mut cur: Option<String> = None;
    for line in src.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("newmtl") => cur = it.next().map(str::to_string),
            Some("Kd") => {
                let v: Vec<f32> = it.filter_map(|x| x.parse().ok()).collect();
                if let (Some(name), true) = (&cur, v.len() >= 3) {
                    m.insert(name.clone(), [v[0].clamp(0.0, 1.0), v[1].clamp(0.0, 1.0), v[2].clamp(0.0, 1.0)]);
                }
            }
            _ => {}
        }
    }
    m
}

/// Names of the material libraries an OBJ asks for.
pub fn mtl_names(obj: &str) -> Vec<String> {
    obj.lines().filter_map(|l| l.trim().strip_prefix("mtllib ")).map(|s| s.trim().to_string()).collect()
}

/// Parses an OBJ (and its materials, if given) into a model. `max_tris` guards against huge files.
pub fn parse_obj(name: &str, obj: &str, mtl: Option<&str>, max_tris: usize) -> Result<ObjModel, String> {
    let mats = mtl.map(parse_mtl).unwrap_or_default();
    let mut pos: Vec<[f32; 3]> = Vec::new();
    let mut nor: Vec<[f32; 3]> = Vec::new();
    let mut scale = 1.0f32;
    let mut color = DEFAULT_COLOR;
    // (corner positions, corner normals if any, colour)
    let mut faces: Vec<(Vec<usize>, Vec<Option<usize>>, [f32; 3])> = Vec::new();
    for (ln, raw) in obj.lines().enumerate() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix('#') {
            if let Some(v) = rest.trim().strip_prefix("wolfcraft-scale") {
                if let Ok(k) = v.trim().parse::<f32>() {
                    if k > 0.0 && k.is_finite() {
                        scale = k;
                    }
                }
            }
            continue;
        }
        let mut it = line.split_whitespace();
        let Some(tag) = it.next() else { continue };
        let nums = |it: std::str::SplitWhitespace| -> Vec<f32> { it.filter_map(|x| x.parse().ok()).collect() };
        match tag {
            "v" => {
                let v = nums(it);
                if v.len() < 3 || v.iter().any(|x| !x.is_finite()) {
                    return Err(format!("{name}: bad vertex on line {}", ln + 1));
                }
                pos.push([v[0], v[1], v[2]]);
            }
            "vn" => {
                let v = nums(it);
                if v.len() >= 3 {
                    nor.push([v[0], v[1], v[2]]);
                }
            }
            "usemtl" => color = it.next().and_then(|n| mats.get(n)).copied().unwrap_or(DEFAULT_COLOR),
            "f" => {
                let mut ps = Vec::new();
                let mut ns = Vec::new();
                for tok in it {
                    let mut parts = tok.split('/');
                    let vi: i64 = parts.next().and_then(|x| x.parse().ok()).ok_or_else(|| format!("{name}: bad face on line {}", ln + 1))?;
                    let ni: Option<i64> = parts.nth(1).and_then(|x| x.parse().ok());
                    let fix = |i: i64, len: usize| -> Option<usize> {
                        let k = if i < 0 { len as i64 + i } else { i - 1 };
                        (k >= 0 && (k as usize) < len).then_some(k as usize)
                    };
                    ps.push(fix(vi, pos.len()).ok_or_else(|| format!("{name}: face index out of range on line {}", ln + 1))?);
                    ns.push(ni.and_then(|n| fix(n, nor.len())));
                }
                if ps.len() >= 3 {
                    faces.push((ps, ns, color));
                }
            }
            _ => {}
        }
    }
    if faces.is_empty() {
        return Err(format!("{name}: no faces"));
    }
    let tris: usize = faces.iter().map(|f| f.0.len() - 2).sum();
    if tris > max_tris {
        return Err(format!("{name}: {tris} triangles is too many (limit {max_tris})"));
    }
    // Bounds, then move the model onto the floor, centred on whole cells.
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k] * scale);
            hi[k] = hi[k].max(p[k] * scale);
        }
    }
    let cells = |a: f32, b: f32| {
        let n = ((b - a - 0.1).max(0.0)).ceil().max(1.0) as i32; // cells wide
        let first = -((n - 1) / 2);
        (first, first + n - 1)
    };
    let (x0, x1) = cells(lo[0], hi[0]);
    let (z0, z1) = cells(lo[2], hi[2]);
    let h = ((hi[1] - lo[1] - 0.1).max(0.0)).ceil() as i32;
    let off = [
        (x0 + x1) as f32 * 0.5 - (lo[0] + hi[0]) * 0.5,
        -lo[1],
        (z0 + z1) as f32 * 0.5 - (lo[2] + hi[2]) * 0.5,
    ];
    let place = |p: [f32; 3]| [p[0] * scale + off[0], p[1] * scale + off[1], p[2] * scale + off[2]];
    let mut verts = Vec::new();
    for (ps, ns, col) in &faces {
        let c0 = place(pos[ps[0]]);
        for t in 1..ps.len() - 1 {
            let idx = [0, t, t + 1];
            let p = idx.map(|i| place(pos[ps[i]]));
            let e1 = [p[1][0] - c0[0], p[1][1] - c0[1], p[1][2] - c0[2]];
            let e2 = [p[2][0] - c0[0], p[2][1] - c0[1], p[2][2] - c0[2]];
            let mut fnorm = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            let l = (fnorm[0] * fnorm[0] + fnorm[1] * fnorm[1] + fnorm[2] * fnorm[2]).sqrt();
            if l < 1e-9 {
                continue; // degenerate sliver
            }
            fnorm = [fnorm[0] / l, fnorm[1] / l, fnorm[2] / l];
            for (k, i) in idx.iter().enumerate() {
                let n = ns[*i].map(|j| nor[j]).filter(|n| (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]) > 1e-9).map(|n| {
                    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                    [n[0] / l, n[1] / l, n[2] / l]
                });
                verts.push(ModelVertex { pos: p[k], normal: n.unwrap_or(fnorm), color: *col, uv: [0.0, 0.0], tex: 0.0 });
            }
        }
    }
    Ok(ObjModel { name: name.to_string(), verts, cells: (x0, x1, z0, z1, h.max(1)) })
}

// ---------------------------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------------------------

static REGISTRY: OnceLock<RwLock<Vec<ObjModel>>> = OnceLock::new();

const BUILTIN: &[(&str, &str, &str)] = &[
    ("lowpoly_rock", include_str!("../assets/models/lowpoly_rock.obj"), include_str!("../assets/models/lowpoly_rock.mtl")),
    ("lowpoly_hut", include_str!("../assets/models/lowpoly_hut.obj"), include_str!("../assets/models/lowpoly_hut.mtl")),
];

/// Ids of the models that ship with the game, in registry order.
pub const ROCK: u16 = 0;
pub const HUT: u16 = 1;

fn registry() -> &'static RwLock<Vec<ObjModel>> {
    REGISTRY.get_or_init(|| {
        let v = BUILTIN.iter().filter_map(|(n, o, m)| parse_obj(n, o, Some(m), 20_000).ok()).collect();
        RwLock::new(v)
    })
}

/// Adds a model; returns its id for `PropKind::Obj`. A model with the same name is replaced.
pub fn register(model: ObjModel) -> u16 {
    let mut g = registry().write().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = g.iter().position(|m| m.name == model.name) {
        g[i] = model;
        return i as u16;
    }
    g.push(model);
    (g.len() - 1) as u16
}

/// Loads every `*.obj` (with its `.mtl` next to it) from a folder; returns the ids and the
/// problems found. Files are limited to 20k triangles each.
pub fn load_dir(dir: &std::path::Path) -> (Vec<u16>, Vec<String>) {
    let (mut ids, mut errs) = (Vec::new(), Vec::new());
    let Ok(rd) = std::fs::read_dir(dir) else { return (ids, errs) };
    let mut files: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("obj"))).collect();
    files.sort();
    for p in files {
        let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("model").to_string();
        let Ok(src) = std::fs::read_to_string(&p) else {
            errs.push(format!("{name}: cannot read"));
            continue;
        };
        let mtl = mtl_names(&src).iter().find_map(|n| std::fs::read_to_string(dir.join(n)).ok()).or_else(|| std::fs::read_to_string(p.with_extension("mtl")).ok());
        match parse_obj(&name, &src, mtl.as_deref(), 20_000) {
            Ok(m) => ids.push(register(m)),
            Err(e) => errs.push(e),
        }
    }
    (ids, errs)
}

/// Looks a model up by id.
pub fn get(id: u16) -> Option<ObjModel> {
    registry().read().ok().and_then(|g| g.get(id as usize).cloned())
}

pub fn cells(id: u16) -> (i32, i32, i32, i32, i32) {
    registry().read().ok().and_then(|g| g.get(id as usize).map(|m| m.cells)).unwrap_or((0, 0, 0, 0, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUBE: &str = "mtllib c.mtl\nusemtl red\nv 0 0 0\nv 2 0 0\nv 2 1 0\nv 0 1 0\nv 0 0 3\nv 2 0 3\nv 2 1 3\nv 0 1 3\nf 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n";

    #[test]
    fn parses_quads_materials_and_centres_on_cells() {
        let m = parse_obj("box", CUBE, Some("newmtl red\nKd 0.9 0.1 0.1\n"), 100).unwrap();
        assert_eq!(m.verts.len(), 6 * 6, "6 quads -> 12 triangles");
        assert!(m.verts.iter().all(|v| v.color == [0.9, 0.1, 0.1]));
        // 2 wide x 3 long, 1 high: two and three cells, one cell tall.
        let (x0, x1, z0, z1, h) = m.cells;
        assert_eq!((x1 - x0 + 1, z1 - z0 + 1, h), (2, 3, 1));
        let ys: Vec<f32> = m.verts.iter().map(|v| v.pos[1]).collect();
        assert!(ys.iter().cloned().fold(f32::MAX, f32::min).abs() < 1e-5, "stands on the floor");
        // Inside the cells' extent.
        for v in &m.verts {
            assert!(v.pos[0] >= x0 as f32 - 0.5 - 1e-4 && v.pos[0] <= x1 as f32 + 0.5 + 1e-4);
            assert!(v.pos[2] >= z0 as f32 - 0.5 - 1e-4 && v.pos[2] <= z1 as f32 + 0.5 + 1e-4);
        }
    }

    #[test]
    fn scale_comment_negative_indices_and_slashes_work() {
        let src = "# wolfcraft-scale 2\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvn 0 0 1\nf -3//1 -2//1 -1//1\n";
        let m = parse_obj("t", src, None, 10).unwrap();
        assert_eq!(m.verts.len(), 3);
        assert!(m.verts.iter().all(|v| v.normal == [0.0, 0.0, 1.0]));
        let h = m.verts.iter().map(|v| v.pos[1]).fold(0.0f32, f32::max);
        assert!((h - 2.0).abs() < 1e-5, "scaled by 2, got {h}");
    }

    #[test]
    fn bad_files_are_errors_not_panics() {
        assert!(parse_obj("a", "", None, 10).is_err());
        assert!(parse_obj("a", "v 0 0 0\nf 1 2 3\n", None, 10).is_err());
        assert!(parse_obj("a", "v 0 0\n", None, 10).is_err());
        assert!(parse_obj("a", "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", None, 0).is_err(), "triangle limit");
    }

    #[test]
    fn builtin_models_load_and_face_outwards() {
        for id in [ROCK, HUT] {
            let m = get(id).expect("builtin model");
            assert!(m.verts.len() >= 30, "{}", m.name);
            let n = m.verts.len() as f32;
            let c = m.verts.iter().fold([0.0f32; 3], |a, v| [a[0] + v.pos[0] / n, a[1] + v.pos[1] / n, a[2] + v.pos[2] / n]);
            let out = m.verts.iter().filter(|v| (0..3).map(|k| (v.pos[k] - c[k]) * v.normal[k]).sum::<f32>() > 0.0).count();
            assert!(out as f32 / n > 0.8, "{}: only {out}/{n} normals face outwards", m.name);
        }
    }

    #[test]
    fn load_dir_registers_user_models() {
        let dir = std::env::temp_dir().join(format!("wc_models_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("crate.obj"), CUBE.replace("c.mtl", "crate.mtl")).unwrap();
        std::fs::write(dir.join("crate.mtl"), "newmtl red\nKd 0 1 0\n").unwrap();
        std::fs::write(dir.join("broken.obj"), "f 1 2 3\n").unwrap();
        let (ids, errs) = load_dir(&dir);
        assert_eq!(ids.len(), 1);
        assert_eq!(errs.len(), 1);
        assert_eq!(get(ids[0]).unwrap().verts[0].color, [0.0, 1.0, 0.0]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
