//! Real high-resolution block textures for the HD packs (32×, 64×, 128×).
//!
//! These are painted directly at the target size from resolution-independent, seamlessly
//! tiling noise (value noise, fractal noise, Voronoi cells), so a 128× texture has 128× detail:
//! individual pebbles, wood grain, bark crevices, leaf shapes, mortar joints. Tiles without an
//! HD painter fall back to the smooth upscale of the 16× art.

use super::{Rgb, hash};
use crate::image::Image;

/// Seamless value noise on a `period`×`period` lattice; `u`, `v` in lattice units.
fn vnoise(u: f32, v: f32, period: u32, seed: u32) -> f32 {
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = (u - x0, v - y0);
    let p = period.max(1) as i64;
    let w = |x: f32, y: f32| {
        let xi = (x as i64).rem_euclid(p) as u32;
        let yi = (y as i64).rem_euclid(p) as u32;
        (hash(xi, yi, seed) & 0xFFFF) as f32 / 65535.0
    };
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(fx), s(fy));
    let a = w(x0, y0) + (w(x0 + 1.0, y0) - w(x0, y0)) * sx;
    let b = w(x0, y0 + 1.0) + (w(x0 + 1.0, y0 + 1.0) - w(x0, y0 + 1.0)) * sx;
    a + (b - a) * sy
}

/// Fractal noise 0..1 over the tile (`x`, `y` in 0..1), starting at `base` cells per tile.
fn fbm(x: f32, y: f32, base: u32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut p) = (0.0, 1.0, 0.0, base);
    for o in 0..octaves {
        sum += vnoise(x * p as f32, y * p as f32, p, seed.wrapping_add(o * 1013)) * amp;
        norm += amp;
        amp *= 0.5;
        p *= 2;
    }
    sum / norm
}

/// Seamless Voronoi over `cells`×`cells` cells: (nearest distance, second distance, cell id),
/// distances in cell units.
fn worley(x: f32, y: f32, cells: u32, seed: u32) -> (f32, f32, u32) {
    let (u, v) = (x * cells as f32, y * cells as f32);
    let (cx, cy) = (u.floor() as i64, v.floor() as i64);
    let n = cells as i64;
    let (mut d1, mut d2, mut id) = (9.0f32, 9.0f32, 0u32);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (gx, gy) = (cx + dx, cy + dy);
            let (wx, wy) = (gx.rem_euclid(n) as u32, gy.rem_euclid(n) as u32);
            let h = hash(wx, wy, seed);
            let px = gx as f32 + 0.15 + 0.7 * ((h & 0xFFFF) as f32 / 65535.0);
            let py = gy as f32 + 0.15 + 0.7 * ((h >> 16) as f32 / 65535.0);
            let d = ((px - u).powi(2) + (py - v).powi(2)).sqrt();
            if d < d1 {
                d2 = d1;
                d1 = d;
                id = h;
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    (d1, d2, id)
}

fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

fn unit(h: u32) -> f32 {
    (h & 0xFFFF) as f32 / 65535.0
}

/// Paints a `size`×`size` tile from a function of the tile coordinates (0..1) returning a colour
/// and alpha.
fn paint(size: u32, f: impl Fn(f32, f32) -> (Rgb, f32)) -> Image {
    let mut img = Image::new(size, size);
    let px = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    for y in 0..size {
        for x in 0..size {
            let (c, a) = f((x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
            img.set(x, y, [px(c.0), px(c.1), px(c.2), px(a)]);
        }
    }
    img
}

fn solid(size: u32, f: impl Fn(f32, f32) -> Rgb) -> Image {
    paint(size, |x, y| (f(x, y), 1.0))
}

// ---- natural surfaces ----

fn stone(x: f32, y: f32, base: Rgb, seed: u32) -> Rgb {
    let m = fbm(x, y, 4, 5, seed);
    let fine = fbm(x, y, 32, 2, seed + 7);
    let (d1, d2, _) = worley(x, y, 5, seed + 3);
    // Thin dark fissures along some cell borders.
    let crack = if d2 - d1 < 0.035 && fbm(x, y, 3, 2, seed + 9) > 0.55 { 0.72 } else { 1.0 };
    base.scale((0.78 + 0.36 * m + 0.12 * (fine - 0.5)) * crack)
}

fn dirt(x: f32, y: f32, seed: u32) -> Rgb {
    let base = rgb(121, 85, 58);
    let m = fbm(x, y, 4, 5, seed);
    let mut c = base.scale(0.75 + 0.45 * m);
    // Pebbles and grit.
    let (d1, _, id) = worley(x, y, 9, seed + 1);
    if d1 < 0.22 && unit(id) < 0.35 {
        let k = 1.0 - d1 / 0.22;
        c = c.lerp(rgb(150, 132, 112).scale(0.8 + 0.3 * unit(id >> 3)), 0.8).scale(0.85 + 0.25 * k);
    }
    if fbm(x, y, 48, 1, seed + 5) > 0.72 {
        c = c.scale(0.8);
    }
    c
}

fn grass(x: f32, y: f32, seed: u32) -> Rgb {
    grass_c(x, y, rgb(78, 140, 50), seed)
}

fn grass_c(x: f32, y: f32, base: Rgb, seed: u32) -> Rgb {
    let m = fbm(x, y, 3, 4, seed);
    // Blades: thin streaks in many directions, from hashed short strokes.
    let (_, _, id) = worley(x, y, 40, seed + 2);
    let fine = fbm(x, y, 64, 2, seed + 3);
    let tone = 0.82 + 0.12 * unit(id) + 0.35 * (fine - 0.5) + 0.1;
    let mut c = base.scale(tone * (0.85 + 0.3 * m));
    if unit(id >> 5) < 0.06 {
        c = c.lerp(rgb(180, 210, 90), 0.5); // sunlit tips
    }
    c
}

fn sand(x: f32, y: f32, base: Rgb, seed: u32) -> Rgb {
    let m = fbm(x, y, 4, 4, seed);
    let grain = fbm(x, y, 64, 1, seed + 3);
    let ripple = ((y * 6.0 + fbm(x, y, 2, 3, seed + 4) * 2.5) * std::f32::consts::TAU).sin();
    base.scale(0.88 + 0.16 * m + 0.12 * (grain - 0.5) + 0.03 * ripple)
}

fn gravel(x: f32, y: f32, seed: u32) -> Rgb {
    let (d1, d2, id) = worley(x, y, 7, seed);
    let palette = [rgb(138, 132, 128), rgb(112, 106, 102), rgb(160, 150, 140), rgb(98, 94, 96), rgb(130, 116, 100)];
    let c = palette[(id % 5) as usize];
    let edge = ((d2 - d1) / 0.18).min(1.0);
    let shade = 1.0 - d1 * 0.45; // rounded pebbles
    c.scale((0.55 + 0.45 * edge) * shade * (0.9 + 0.2 * fbm(x, y, 16, 2, seed + 1)))
}

fn cobble(x: f32, y: f32, base: Rgb, seed: u32, moss: bool) -> Rgb {
    let (d1, d2, id) = worley(x, y, 4, seed);
    let edge = d2 - d1;
    if edge < 0.06 {
        return base.scale(0.38 + 2.0 * edge);
    }
    // Bevel: lighter towards the top-left of each stone, darker at the bottom-right.
    let (dx, dy) = (worley(x - 0.004, y - 0.004, 4, seed).0 - d1, 0.0);
    let _ = dy;
    let bevel = (edge.min(0.25) / 0.25).sqrt();
    let tone = 0.78 + 0.3 * unit(id) + 0.25 * fbm(x, y, 16, 3, seed + 2) - 0.12;
    let mut c = base.scale(tone * (0.7 + 0.3 * bevel) * (1.0 - dx * 8.0).clamp(0.85, 1.15));
    if moss && fbm(x, y, 4, 4, seed + 11) > 0.56 {
        c = c.lerp(rgb(84, 122, 58), 0.75);
    }
    c
}

fn leaves(x: f32, y: f32, base: Rgb, seed: u32) -> Rgb {
    // Overlapping leaves: two Voronoi layers, each leaf lit from the top-left.
    let mut c = base.scale(0.42);
    for (layer, cells) in [(0u32, 7u32), (1, 11)] {
        let (d1, _, id) = worley(x + 0.03 * layer as f32, y, cells, seed + layer * 31);
        let r = 0.42 + 0.1 * unit(id);
        if d1 < r {
            let k = 1.0 - d1 / r;
            let tone = 0.7 + 0.35 * unit(id >> 4) + 0.25 * k;
            c = base.scale(tone);
        }
    }
    c.scale(0.9 + 0.2 * fbm(x, y, 8, 2, seed + 5))
}

fn ore(x: f32, y: f32, color: Rgb, seed: u32) -> Rgb {
    let s = stone(x, y, rgb(128, 128, 132), seed);
    let (d1, _, id) = worley(x, y, 6, seed + 50);
    let r = 0.28 + 0.12 * unit(id);
    let d1 = d1 + 0.22 * (fbm(x, y, 12, 2, seed + 52) - 0.5);
    if unit(id >> 8) < 0.55 && d1 < r {
        let k = 1.0 - d1 / r;
        // Crystal facets: bright core, dark rim.
        let facet = 0.7 + 0.5 * k + 0.2 * (fbm(x, y, 24, 1, seed + 51) - 0.5);
        return color.scale(facet);
    }
    s
}

// ---- wood ----

fn planks(x: f32, y: f32, wood: Rgb, seed: u32) -> Rgb {
    let boards = 4.0;
    let row = (y * boards).floor();
    let fy = y * boards - row;
    let shift = unit(hash(row as u32, 0, seed));
    // Board ends: one joint per board at a different place.
    let joint = ((x + shift).fract() - 0.5).abs() < 0.008;
    if fy < 0.06 || joint {
        return wood.scale(0.45);
    }
    let grain = fbm(x, y, 2, 3, seed + row as u32);
    let lines = (((fy + grain * 0.6) * 9.0) * std::f32::consts::TAU).sin() * 0.5 + 0.5;
    let tone = 0.82 + 0.14 * lines + 0.12 * (unit(hash(row as u32, 1, seed)) - 0.5) + 0.1 * fbm(x, y, 32, 2, seed + 3);
    // Top edge of each board catches the light.
    let edge = if fy < 0.12 { 1.1 } else if fy > 0.94 { 0.85 } else { 1.0 };
    wood.scale(tone * edge)
}

fn bark(x: f32, y: f32, base: Rgb, seed: u32, birch: bool) -> Rgb {
    if birch {
        let m = fbm(x, y, 4, 3, seed);
        let mut c = rgb(222, 218, 205).scale(0.88 + 0.15 * m);
        // Dark horizontal lenticels.
        let (d1, _, id) = worley(x, y * 3.0, 5, seed + 1);
        if d1 < 0.22 && unit(id) < 0.6 {
            c = rgb(45, 42, 40);
        }
        return c;
    }
    // Straight vertical ridges with dark crevices, broken up a little along their length.
    let wobble = fbm(x, y * 2.0, 4, 2, seed) - 0.5;
    let crev = ((x * 8.0 + wobble * 0.5) * std::f32::consts::TAU).sin();
    let breaks = fbm(x * 8.0, y * 2.0, 2, 2, seed + 2);
    let k = if crev > 0.55 && breaks > 0.35 { 0.55 } else { 0.82 + 0.22 * (crev * 0.5 + 0.5) };
    base.scale(k * (0.9 + 0.2 * fbm(x * 4.0, y, 4, 2, seed + 4)))
}

fn log_top(x: f32, y: f32, wood: Rgb, bark_c: Rgb, seed: u32) -> Rgb {
    let (dx, dy) = (x - 0.5, y - 0.5);
    let r = (dx * dx + dy * dy).sqrt();
    let edge = dx.abs().max(dy.abs());
    if edge > 0.44 {
        return bark_c.scale(0.8 + 0.3 * fbm(x, y, 16, 2, seed));
    }
    let rings = ((r * 11.0 + fbm(x, y, 4, 3, seed + 1) * 0.8) * std::f32::consts::TAU).sin() * 0.5 + 0.5;
    wood.scale(0.8 + 0.25 * rings).scale(0.95 + 0.1 * fbm(x, y, 32, 1, seed + 2))
}

// ---- masonry ----

#[allow(dead_code)]
fn bricks(x: f32, y: f32, seed: u32) -> Rgb {
    let rows = 4.0;
    let row = (y * rows).floor();
    let fy = y * rows - row;
    let off = if row as i32 % 2 == 0 { 0.0 } else { 0.25 };
    let bx = ((x + off) * 2.0).fract();
    let col = ((x + off) * 2.0).floor();
    let mortar = rgb(190, 182, 168);
    if fy < 0.1 || bx < 0.05 {
        return mortar.scale(0.85 + 0.2 * fbm(x, y, 32, 1, seed));
    }
    let tone = unit(hash(col as u32, row as u32, seed));
    let base = rgb(150, 66, 50).lerp(rgb(120, 52, 44), tone);
    let bevel = if fy < 0.18 { 1.12 } else if fy > 0.93 { 0.85 } else { 1.0 };
    base.scale(bevel * (0.85 + 0.3 * fbm(x, y, 16, 3, seed + 2)))
}

fn stone_bricks(x: f32, y: f32, seed: u32, mossy: bool, cracked: bool) -> Rgb {
    let row = (y * 2.0).floor();
    let fy = y * 2.0 - row;
    let off = if row as i32 % 2 == 0 { 0.0 } else { 0.5 };
    let bx = (x + off).fract();
    let base = rgb(128, 128, 128);
    if fy < 0.05 || bx < 0.025 {
        return base.scale(0.45);
    }
    let tone = unit(hash(((x + off).floor()) as u32, row as u32, seed));
    let bevel = if fy < 0.1 || bx < 0.06 { 1.15 } else if fy > 0.95 || bx > 0.975 { 0.75 } else { 1.0 };
    let mut c = stone(x, y, base, seed).scale((0.92 + 0.12 * tone) * bevel);
    if cracked {
        let (d1, d2, _) = worley(x, y, 3, seed + 8);
        if d2 - d1 < 0.025 && fbm(x, y, 2, 2, seed + 9) > 0.45 {
            c = c.scale(0.45);
        }
    }
    if mossy && fbm(x, y, 5, 4, seed + 4) > 0.55 {
        c = c.lerp(rgb(80, 118, 56), 0.7);
    }
    c
}

// ---- Strike Arena: concrete, brick, steel and crates (realistic, grimy) ----

fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let k = ((t - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Pores and pits of poured concrete: a few tiny dark dots.
fn pits(x: f32, y: f32, seed: u32, amount: f32) -> f32 {
    let (d1, _, id) = worley(x, y, 28, seed);
    if unit(id) < amount && d1 < 0.22 { 0.72 } else { 1.0 }
}

/// A wall panel: poured concrete with a seam and bolt heads on the edges, rain streaks and grime.
fn concrete_wall(x: f32, y: f32, seed: u32) -> Rgb {
    let base = rgb(168, 166, 160);
    let mottle = 0.80 + 0.30 * fbm(x, y, 4, 5, seed);
    let fine = 0.95 + 0.10 * fbm(x, y, 48, 2, seed + 3);
    // Vertical rain streaks: dark runs from the top of the panel, stronger in places.
    let streak = fbm(x, 0.5, 36, 2, seed + 5);
    let run = smooth(0.58, 0.8, streak) * (0.55 + 0.45 * (1.0 - y));
    let grime = 1.0 - 0.26 * run;
    let mut c = base.scale(mottle * fine * grime * pits(x, y, seed + 9, 0.2));
    // Panel edge: a dark seam, a lighter chamfer next to it.
    let e = x.min(y).min(1.0 - x).min(1.0 - y);
    if e < 0.022 {
        c = c.scale(0.45);
    } else if e < 0.05 {
        c = c.scale(1.12);
    }
    // Bolt heads in the corners.
    for (bx, by) in [(0.12, 0.12), (0.88, 0.12), (0.12, 0.88), (0.88, 0.88)] {
        let d = ((x - bx).powi(2) + (y - by).powi(2)).sqrt();
        if d < 0.028 {
            c = rgb(70, 70, 74).scale(0.9 + 0.3 * (1.0 - d * 30.0).max(0.0));
        } else if d < 0.04 {
            c = c.scale(0.7);
        }
    }
    c
}

/// Weathered brick: small bricks of different tones, sandy mortar, soot and a few chipped ones.
fn brick_wall(x: f32, y: f32, seed: u32) -> Rgb {
    let rows = 8.0;
    let row = (y * rows).floor();
    let fy = y * rows - row;
    let off = if row as i32 % 2 == 0 { 0.0 } else { 0.125 };
    let u = (x + off) * 4.0;
    let col = u.floor();
    let fx = u - col;
    let grit = 0.9 + 0.2 * fbm(x, y, 40, 2, seed + 4);
    if fy < 0.13 || fx < 0.07 {
        return rgb(164, 156, 142).scale(0.7 * grit);
    }
    let tone = unit(hash(col as u32, row as u32, seed));
    let mut c = rgb(160, 70, 52).lerp(rgb(112, 46, 38), tone);
    if unit(hash(col as u32, row as u32, seed + 7)) > 0.88 {
        c = rgb(128, 62, 48).lerp(rgb(86, 40, 34), tone);
    }
    // Faces catch light on the top edge and fall into shade at the bottom.
    let shade = if fy < 0.24 { 1.12 } else if fy > 0.92 { 0.8 } else { 1.0 };
    let soot = 1.0 - 0.34 * smooth(0.55, 0.85, fbm(x, y, 3, 4, seed + 2));
    c.scale(shade * soot * (0.82 + 0.34 * fbm(x, y, 24, 3, seed + 6)) * grit)
}

/// Steel diamond plate: raised ridges in a checkerboard of diagonals, scratched and dull.
fn steel_plate(x: f32, y: f32, seed: u32) -> Rgb {
    let a = (x * 6.0).fract() - 0.5;
    let b = (y * 6.0).fract() - 0.5;
    let odd = ((x * 6.0).floor() as i32 + (y * 6.0).floor() as i32) % 2 != 0;
    let (along, perp) = if odd { ((a + b) * 0.707, (a - b) * 0.707) } else { ((a - b) * 0.707, (a + b) * 0.707) };
    let ridge = smooth(0.14, 0.0, perp.abs()) * smooth(0.34, 0.08, along.abs());
    let base = rgb(126, 132, 140);
    let scratch = 0.92 + 0.16 * fbm(x * 0.9, y, 60, 2, seed + 1);
    let wear = 0.85 + 0.3 * fbm(x, y, 4, 4, seed + 2);
    let mut c = base.scale((0.82 + 0.5 * ridge) * scratch * wear);
    let e = x.min(y).min(1.0 - x).min(1.0 - y);
    if e < 0.03 {
        c = c.scale(0.55);
    }
    c
}

/// A wooden crate: a frame, vertical boards with grain, a cross brace and nails.
fn crate_wood(x: f32, y: f32, seed: u32) -> Rgb {
    let wood = rgb(150, 110, 66);
    let grain = 0.86 + 0.28 * fbm(x, 0.5, 44, 2, seed) * 0.6 + 0.2 * fbm(x, y, 6, 3, seed + 1) * 0.5;
    let e = x.min(y).min(1.0 - x).min(1.0 - y);
    let frame = e < 0.13;
    let board = ((x * 4.0).fract() < 0.04) && !frame;
    // Diagonal brace from corner to corner.
    let brace = (x - y).abs() < 0.075 && !frame;
    let mut c = wood.scale(grain * (0.9 + 0.2 * unit(hash((x * 4.0) as u32, 0, seed + 3))));
    if frame {
        c = wood.scale(0.9 * grain).lerp(rgb(120, 86, 50), 0.4);
    }
    if brace {
        c = rgb(166, 124, 76).scale(grain * 1.04);
    }
    if board {
        c = c.scale(0.5);
    }
    // Edges between pieces.
    if (e > 0.125 && e < 0.14) || ((x - y).abs() > 0.073 && (x - y).abs() < 0.085 && !frame) {
        c = c.scale(0.55);
    }
    // Nails.
    for (nx, ny) in [(0.065, 0.065), (0.935, 0.065), (0.065, 0.935), (0.935, 0.935), (0.5, 0.065), (0.5, 0.935)] {
        if ((x - nx as f32).powi(2) + (y - ny as f32).powi(2)).sqrt() < 0.022 {
            c = rgb(60, 58, 56);
        }
    }
    c
}

/// Cinder blocks: rough grey blocks in running bond with deep mortar joints.
fn cinder_block(x: f32, y: f32, seed: u32) -> Rgb {
    let row = (y * 4.0).floor();
    let fy = y * 4.0 - row;
    let off = if row as i32 % 2 == 0 { 0.0 } else { 0.25 };
    let u = (x + off) * 2.0;
    let col = u.floor();
    let fx = u - col;
    let rough = 0.84 + 0.3 * fbm(x, y, 20, 4, seed);
    if fy < 0.1 || fx < 0.05 {
        return rgb(88, 86, 82).scale(0.8 + 0.3 * fbm(x, y, 40, 2, seed + 1));
    }
    let tone = 0.92 + 0.16 * unit(hash(col as u32, row as u32, seed + 2));
    let shade = if fy < 0.2 { 1.1 } else if fy > 0.93 { 0.8 } else { 1.0 };
    rgb(156, 154, 148).scale(rough * tone * shade * pits(x, y, seed + 5, 0.5))
}

/// Concrete floor: slabs with expansion joints, hairline cracks and dark oil stains.
fn concrete_floor(x: f32, y: f32, seed: u32) -> Rgb {
    let base = rgb(140, 140, 137);
    let mottle = 0.84 + 0.26 * fbm(x, y, 3, 5, seed);
    let fine = 0.94 + 0.12 * fbm(x, y, 56, 2, seed + 2);
    let mut c = base.scale(mottle * fine * pits(x, y, seed + 4, 0.18));
    // Oil and tyre marks.
    let stain = smooth(0.62, 0.8, fbm(x, y, 2, 4, seed + 6));
    c = c.scale(1.0 - 0.3 * stain);
    // Hairline cracks.
    let (d1, d2, _) = worley(x, y, 4, seed + 8);
    if d2 - d1 < 0.02 && fbm(x, y, 3, 2, seed + 9) > 0.5 {
        c = c.scale(0.55);
    }
    // Slab joints on the edges and across the middle.
    let j = x.min(y).min(1.0 - x).min(1.0 - y);
    let mid = (x - 0.5).abs().min((y - 0.5).abs());
    if j < 0.012 || mid < 0.008 {
        c = c.scale(0.5);
    }
    c
}

fn sandstone(x: f32, y: f32, seed: u32) -> Rgb {
    let layer = ((y * 7.0 + fbm(x, y, 2, 2, seed) * 0.6) * std::f32::consts::TAU).sin() * 0.5 + 0.5;
    sand(x, y, rgb(222, 205, 150), seed).scale(0.9 + 0.12 * layer)
}


// ---- storage blocks, fabrics, glass and more (second HD batch) ----

/// Metal storage block: four plates with a seam between them, brushed lines, a soft light
/// from the top, a bevel round the edge and a rivet in each corner.
fn metal(x: f32, y: f32, base: Rgb, seed: u32) -> Rgb {
    let edge = x.min(y).min(1.0 - x).min(1.0 - y);
    if edge < 0.03 {
        return base.scale(if x < y || y < 0.03 { 1.22 } else { 0.6 });
    }
    // Seams through the middle: dark line, light lip below/right of it.
    let (sx, sy) = ((x - 0.5).abs(), (y - 0.5).abs());
    if sx < 0.012 || sy < 0.012 {
        return base.scale(0.62);
    }
    if (sx < 0.03 && x > 0.5) || (sy < 0.03 && y > 0.5) {
        return base.scale(1.15);
    }
    let brushed = fbm(x, y * 16.0, 16, 2, seed) - 0.5;
    let mut c = base.scale((0.95 + 0.07 * brushed) * (1.08 - 0.16 * y));
    for (cx, cy) in [(0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9), (0.4, 0.4), (0.6, 0.6), (0.4, 0.6), (0.6, 0.4)] {
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        if d < 0.03 {
            c = base.scale(if (x - cx) + (y - cy) < 0.0 { 1.3 } else { 0.68 });
        }
    }
    c
}

/// Gem storage block: cut facets in a 4x4 grid, each lit from the top-left.
fn gem(x: f32, y: f32, base: Rgb, seed: u32) -> Rgb {
    let (gx, gy) = ((x * 4.0).fract(), (y * 4.0).fract());
    let cell = hash((x * 4.0) as u32, (y * 4.0) as u32, seed);
    let tone = 0.85 + 0.2 * unit(cell);
    let facet = if gx < 0.12 || gy < 0.12 { 1.3 } else if gx > 0.88 || gy > 0.88 { 0.65 } else if gx + gy < 1.0 { 1.08 } else { 0.92 };
    base.scale(tone * facet)
}

/// Knitted wool: rows of V-shaped stitches with soft fuzz.
fn wool(x: f32, y: f32, base: Rgb, seed: u32) -> Rgb {
    let row = (y * 16.0).floor();
    let fy = (y * 16.0).fract();
    let shift = if row as i32 % 2 == 0 { 0.0 } else { 0.5 };
    let fx = (x * 16.0 + shift).fract();
    let v = 1.0 - ((fx - 0.5).abs() * 2.0 - fy).abs();
    let fuzz = fbm(x, y, 32, 2, seed) - 0.5;
    base.scale(0.8 + 0.25 * v.clamp(0.0, 1.0) + 0.12 * fuzz)
}

/// Clear glass: a light frame and two streaks, see-through inside (alpha 0).
fn glass(x: f32, y: f32) -> (Rgb, f32) {
    let edge = x.min(y).min(1.0 - x).min(1.0 - y);
    if edge < 0.06 {
        return (rgb(210, 230, 238).scale(if x < y { 1.05 } else { 0.85 }), 1.0);
    }
    let d = x - y;
    if (d - 0.25).abs() < 0.025 || ((d - 0.4).abs() < 0.012 && x > 0.5) {
        return (rgb(245, 250, 255), 0.85);
    }
    (rgb(255, 255, 255), 0.0)
}

/// Stained glass: tinted panel with a lighter frame and a streak.
fn stained(x: f32, y: f32, tint: Rgb) -> Rgb {
    let edge = x.min(y).min(1.0 - x).min(1.0 - y);
    if edge < 0.06 {
        return tint.scale(1.35);
    }
    let d = x - y;
    let streak = if (d - 0.25).abs() < 0.03 { 1.4 } else { 1.0 };
    tint.scale((0.9 + 0.08 * fbm(x, y, 4, 2, 7)) * streak)
}

fn ribbed(x: f32, y: f32, base: Rgb, ribs: f32, seed: u32) -> Rgb {
    let r = (x * ribs * std::f32::consts::TAU).cos() * 0.5 + 0.5;
    base.scale(0.72 + 0.32 * r + 0.1 * (fbm(x, y, 8, 2, seed) - 0.5))
}

fn bookshelf(x: f32, y: f32, seed: u32) -> Rgb {
    if !(0.12..0.88).contains(&y) || (0.47..0.53).contains(&y) {
        return planks(x, y, rgb(166, 124, 76), seed);
    }
    let shelf = if y < 0.5 { 0 } else { 1 };
    let books = 7.0;
    let b = (x * books).floor();
    let fx = (x * books).fract();
    let h = hash(b as u32, shelf, seed);
    let cols = [rgb(150, 40, 40), rgb(40, 70, 140), rgb(50, 110, 60), rgb(150, 110, 40), rgb(110, 50, 120), rgb(90, 60, 40)];
    let top = if shelf == 0 { 0.12 + 0.08 * unit(h >> 4) } else { 0.53 + 0.08 * unit(h >> 4) };
    if y < top {
        return rgb(40, 28, 20);
    }
    let c = cols[(h % 6) as usize];
    let spine = if fx < 0.12 { 1.25 } else if fx > 0.85 { 0.6 } else { 1.0 };
    let band = if ((y - top) * 30.0).fract() < 0.12 && unit(h >> 8) < 0.5 { 1.4 } else { 1.0 };
    c.scale(spine * band)
}

/// HD painting of a block sprite, or `None` to upscale the 16× art.
static DUST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Switches the arena blocks to the desert look (sand plaster, adobe, sandstone) or back.
pub fn set_dust(on: bool) {
    DUST.store(on, std::sync::atomic::Ordering::Relaxed);
}

// ---- «Пески»: a sun-baked desert town (own art, in the tan palette of old desert maps) ----

/// Sand-coloured plaster, stained by rain, chipped here and there down to the adobe under it.
fn plaster_wall(x: f32, y: f32, seed: u32) -> Rgb {
    let base = rgb(214, 190, 146);
    let mottle = 0.86 + 0.24 * fbm(x, y, 4, 5, seed);
    let fine = 0.95 + 0.1 * fbm(x, y, 48, 2, seed + 2);
    let streak = smooth(0.66, 0.85, fbm(x, 0.5, 18, 2, seed + 4)) * (0.5 + 0.5 * (1.0 - y));
    let mut c = base.scale(mottle * fine * (1.0 - 0.16 * streak));
    // Chips: the plaster has fallen off and the clay brick shows.
    let chip = fbm(x, y, 5, 4, seed + 7);
    if chip > 0.76 {
        let t = smooth(0.76, 0.82, chip) * 0.85;
        let row = (y * 8.0).floor();
        let fy = y * 8.0 - row;
        let brick = if fy < 0.14 { rgb(150, 124, 90) } else { rgb(190, 152, 112).scale(0.9 + 0.2 * unit(hash(((x + if row as i32 % 2 == 0 { 0.0 } else { 0.125 }) * 4.0) as u32, row as u32, seed + 9))) };
        c = c.lerp(brick, t);
    }
    // A long joint line where two coats meet.
    if (y - 0.5).abs() < 0.008 {
        c = c.scale(0.8);
    }
    c
}

/// Adobe blocks: warm tan clay in running bond with sandy mortar.
fn adobe_brick(x: f32, y: f32, seed: u32) -> Rgb {
    let row = (y * 4.0).floor();
    let fy = y * 4.0 - row;
    let off = if row as i32 % 2 == 0 { 0.0 } else { 0.25 };
    let u = (x + off) * 2.0;
    let col = u.floor();
    let fx = u - col;
    let rough = 0.86 + 0.28 * fbm(x, y, 22, 3, seed);
    if fy < 0.1 || fx < 0.05 {
        return rgb(146, 122, 88).scale(0.85 + 0.2 * fbm(x, y, 40, 2, seed + 1));
    }
    let tone = unit(hash(col as u32, row as u32, seed + 2));
    let c = rgb(196, 160, 112).lerp(rgb(176, 138, 96), tone);
    let shade = if fy < 0.2 { 1.1 } else if fy > 0.93 { 0.82 } else { 1.0 };
    c.scale(rough * shade)
}

/// A sandstone slab with fine layers and worn edges.
fn sand_slab(x: f32, y: f32, seed: u32) -> Rgb {
    let layer = 0.9 + 0.14 * fbm(0.5, y, 14, 2, seed);
    let mottle = 0.9 + 0.2 * fbm(x, y, 5, 4, seed + 1);
    let mut c = rgb(222, 198, 150).scale(layer * mottle * pits(x, y, seed + 3, 0.15));
    let e = x.min(y).min(1.0 - x).min(1.0 - y);
    if e < 0.025 {
        c = c.scale(0.7);
    }
    c
}

/// Big sandstone blocks (2×2 to a tile), pitted by wind.
fn sandstone_blocks(x: f32, y: f32, seed: u32) -> Rgb {
    let (fx, fy) = ((x * 2.0).fract(), (y * 2.0).fract());
    let id = unit(hash((x * 2.0) as u32, (y * 2.0) as u32, seed));
    if fx < 0.045 || fy < 0.045 {
        return rgb(150, 126, 92).scale(0.85 + 0.2 * fbm(x, y, 40, 2, seed + 1));
    }
    let layer = 0.92 + 0.12 * fbm(0.5, y, 20, 2, seed + 2);
    let shade = if fy < 0.12 { 1.08 } else if fy > 0.94 { 0.84 } else { 1.0 };
    rgb(206, 178, 128).lerp(rgb(190, 160, 112), id).scale(layer * shade * (0.88 + 0.22 * fbm(x, y, 12, 4, seed + 3)) * pits(x, y, seed + 4, 0.3))
}

/// Packed sand and flagstones with pebbles.
fn dust_floor(x: f32, y: f32, seed: u32) -> Rgb {
    let mottle = 0.88 + 0.22 * fbm(x, y, 3, 5, seed);
    let fine = 0.94 + 0.12 * fbm(x, y, 56, 2, seed + 2);
    let mut c = rgb(196, 170, 128).scale(mottle * fine);
    let (d1, d2, id) = worley(x, y, 3, seed + 5);
    if d2 - d1 < 0.05 {
        c = c.scale(0.78);
    } else {
        c = c.scale(0.94 + 0.1 * unit(id));
    }
    let (p1, _, pid) = worley(x, y, 22, seed + 8);
    if unit(pid) < 0.2 && p1 < 0.18 {
        c = rgb(150, 132, 106).scale(0.9 + 0.2 * unit(pid >> 3));
    }
    c
}

pub fn block(name: &str, size: u32) -> Option<Image> {
    let s = size;
    if DUST.load(std::sync::atomic::Ordering::Relaxed) {
        match name {
            "stone_bricks" => return Some(solid(s, |x, y| plaster_wall(x, y, 61))),
            "bricks" => return Some(solid(s, |x, y| adobe_brick(x, y, 60))),
            "smooth_stone" => return Some(solid(s, |x, y| sand_slab(x, y, 62))),
            "cobblestone" => return Some(solid(s, |x, y| sandstone_blocks(x, y, 9))),
            "baseplate" => return Some(solid(s, |x, y| dust_floor(x, y, 250))),
            _ => {}
        }
    }
    let grass_side = |x: f32, y: f32| {
        let depth = 0.2 + 0.12 * fbm(x, 0.0, 6, 3, 41) + 0.08 * fbm(x, 0.5, 24, 1, 42);
        if y < depth { grass(x, y, 40).scale(0.95) } else if y < depth + 0.03 { dirt(x, y, 43).scale(0.7) } else { dirt(x, y, 43) }
    };
    Some(match name {
        "stone" => solid(s, |x, y| stone(x, y, rgb(128, 128, 130), 1)),
        "dirt" => solid(s, |x, y| dirt(x, y, 2)),
        "grass_top" => solid(s, |x, y| grass(x, y, 40)),
        "grass_side" => solid(s, grass_side),
        "swamp_grass_top" => solid(s, |x, y| grass_c(x, y, rgb(76, 108, 56), 80)),
        "dry_grass_top" => solid(s, |x, y| grass_c(x, y, rgb(140, 158, 82), 81)),
        "moss" => solid(s, |x, y| grass_c(x, y, rgb(84, 130, 52), 82)),
        "swamp_grass_side" | "dry_grass_side" | "podzol_side" => {
            let top = match name {
                "swamp_grass_side" => rgb(76, 108, 56),
                "dry_grass_side" => rgb(140, 158, 82),
                _ => rgb(110, 76, 38),
            };
            solid(s, move |x, y| {
                let depth = 0.2 + 0.12 * fbm(x, 0.0, 6, 3, 41) + 0.08 * fbm(x, 0.5, 24, 1, 42);
                if y < depth { grass_c(x, y, top, 83).scale(0.95) } else if y < depth + 0.03 { dirt(x, y, 43).scale(0.7) } else { dirt(x, y, 43) }
            })
        }
        "snow" => solid(s, |x, y| rgb(240, 245, 250).scale(0.93 + 0.08 * fbm(x, y, 4, 4, 5))),
        "snow_side" => solid(s, |x, y| {
            let depth = 0.22 + 0.1 * fbm(x, 0.0, 6, 3, 44);
            if y < depth { rgb(240, 245, 250).scale(0.95 + 0.05 * fbm(x, y, 8, 2, 45)) } else { dirt(x, y, 43) }
        }),
        "sand" => solid(s, |x, y| sand(x, y, rgb(219, 207, 160), 6)),
        "red_sand" => solid(s, |x, y| sand(x, y, rgb(190, 104, 50), 7)),
        "gravel" => solid(s, |x, y| gravel(x, y, 8)),
        // Strike Arena: grimy concrete, brick, steel and crates.
        "cobblestone" => solid(s, |x, y| cinder_block(x, y, 9)),
        "stone_bricks" => solid(s, |x, y| concrete_wall(x, y, 61)),
        "bricks" => solid(s, |x, y| brick_wall(x, y, 60)),
        "smooth_stone" => solid(s, |x, y| steel_plate(x, y, 62)),
        "planks" => solid(s, |x, y| crate_wood(x, y, 30)),
        "baseplate" => solid(s, |x, y| concrete_floor(x, y, 250)),
        "mossy_cobblestone" => solid(s, |x, y| cobble(x, y, rgb(122, 122, 122), 9, true)),
        "bedrock" => solid(s, |x, y| {
            let (d1, d2, id) = worley(x, y, 6, 10);
            rgb(70, 70, 72).scale(0.4 + 0.9 * unit(id) * ((d2 - d1) * 4.0).min(1.0) + 0.1 * d1)
        }),
        "clay" => solid(s, |x, y| rgb(160, 166, 178).scale(0.9 + 0.15 * fbm(x, y, 4, 4, 11))),
        "obsidian" => solid(s, |x, y| {
            let m = fbm(x, y, 3, 5, 12);
            let streak = if fbm(x, y * 2.0, 4, 3, 13) > 0.62 { 1.8 } else { 1.0 };
            rgb(28, 18, 42).scale((0.7 + 0.6 * m) * streak)
        }),
        "netherrack" => solid(s, |x, y| {
            let (d1, d2, _) = worley(x, y, 6, 14);
            rgb(110, 38, 38).scale((0.65 + 0.5 * fbm(x, y, 4, 5, 15)) * (0.7 + 0.3 * ((d2 - d1) * 5.0).min(1.0)))
        }),
        "sandstone" => solid(s, |x, y| sandstone(x, y, 16)),
        "coal_ore" => solid(s, |x, y| ore(x, y, rgb(40, 40, 42), 20)),
        "iron_ore" => solid(s, |x, y| ore(x, y, rgb(214, 170, 136), 21)),
        "gold_ore" => solid(s, |x, y| ore(x, y, rgb(250, 214, 70), 22)),
        "diamond_ore" => solid(s, |x, y| ore(x, y, rgb(100, 236, 226), 23)),
        "copper_ore" => solid(s, |x, y| ore(x, y, rgb(220, 128, 80), 24)),
        "tin_ore" => solid(s, |x, y| ore(x, y, rgb(200, 210, 214), 25)),
        "silver_ore" => solid(s, |x, y| ore(x, y, rgb(235, 238, 250), 26)),
        "cobalt_ore" => solid(s, |x, y| ore(x, y, rgb(60, 100, 230), 27)),
        "iskrit_ore" => solid(s, |x, y| ore(x, y, rgb(240, 60, 170), 28)),
        "uranium_ore" => solid(s, |x, y| ore(x, y, rgb(120, 245, 80), 29)),
        "birch_planks" => solid(s, |x, y| planks(x, y, rgb(214, 192, 140), 31)),
        "spruce_planks" => solid(s, |x, y| planks(x, y, rgb(118, 84, 52), 32)),
        "acacia_planks" => solid(s, |x, y| planks(x, y, rgb(186, 98, 52), 33)),
        "oak_log_side" => solid(s, |x, y| bark(x, y, rgb(104, 80, 50), 34, false)),
        "spruce_log_side" => solid(s, |x, y| bark(x, y, rgb(70, 50, 32), 35, false)),
        "acacia_log_side" => solid(s, |x, y| bark(x, y, rgb(110, 100, 90), 36, false)),
        "birch_log_side" => solid(s, |x, y| bark(x, y, rgb(220, 216, 204), 37, true)),
        "log_top" => solid(s, |x, y| log_top(x, y, rgb(180, 142, 90), rgb(104, 80, 50), 38)),
        "oak_leaves" => solid(s, |x, y| leaves(x, y, rgb(70, 132, 48), 50)),
        "spruce_leaves" => solid(s, |x, y| leaves(x, y, rgb(48, 98, 58), 51)),
        "birch_leaves" => solid(s, |x, y| leaves(x, y, rgb(104, 146, 62), 52)),
        "acacia_leaves" => solid(s, |x, y| leaves(x, y, rgb(102, 140, 52), 53)),
        "mossy_stone_bricks" => solid(s, |x, y| stone_bricks(x, y, 61, true, false)),
        "cracked_stone_bricks" => solid(s, |x, y| stone_bricks(x, y, 61, false, true)),
        "granite" => solid(s, |x, y| stone(x, y, rgb(160, 110, 90), 63)),
        "marble" => solid(s, |x, y| {
            let vein = (((x + y) * 3.0 + fbm(x, y, 3, 5, 64) * 2.5) * std::f32::consts::TAU).sin().abs();
            rgb(236, 234, 228).scale(if vein < 0.06 { 0.7 } else { 0.95 + 0.05 * fbm(x, y, 8, 2, 65) })
        }),
        "slate" => solid(s, |x, y| stone(x, y, rgb(78, 82, 92), 66).scale(0.9 + 0.15 * (y * 8.0 * std::f32::consts::TAU).sin().abs())),
        "limestone" => solid(s, |x, y| stone(x, y, rgb(200, 194, 170), 67)),
        "mud" => solid(s, |x, y| rgb(76, 60, 50).scale(0.75 + 0.4 * fbm(x, y, 4, 5, 68))),
        "podzol_top" => solid(s, |x, y| dirt(x, y, 69).lerp(rgb(92, 64, 30), 0.4 + 0.3 * fbm(x, y, 6, 3, 70))),
        "basalt_side" => solid(s, |x, y| {
            // Tall hexagonal columns seen from the side: vertical bands with dark joints.
            let band = (x * 4.0).fract();
            let joint = if band < 0.06 { 0.55 } else { 1.0 };
            rgb(96, 96, 104).scale(joint * (0.78 + 0.3 * fbm(x * 4.0, y, 2, 4, 71)))
        }),
        "basalt_top" => solid(s, |x, y| {
            let (d1, d2, id) = worley(x, y, 4, 72);
            rgb(96, 96, 104).scale(if d2 - d1 < 0.05 { 0.5 } else { 0.85 + 0.2 * unit(id) - 0.15 * d1 })
        }),
        "gold_block" => solid(s, |x, y| metal(x, y, rgb(240, 200, 60), 90)),
        "iron_block" => solid(s, |x, y| metal(x, y, rgb(210, 212, 218), 91)),
        "copper_block" => solid(s, |x, y| metal(x, y, rgb(210, 120, 80), 92)),
        "bronze_block" => solid(s, |x, y| metal(x, y, rgb(190, 140, 70), 93)),
        "diamond_block" => solid(s, |x, y| gem(x, y, rgb(110, 230, 222), 94)),
        "uranium_block" => solid(s, |x, y| gem(x, y, rgb(90, 220, 70), 95)),
        "coal_block" => solid(s, |x, y| {
            let (d1, d2, id) = worley(x, y, 6, 96);
            let gloss = if d1 < 0.12 && unit(id) < 0.4 { 1.8 } else { 1.0 };
            rgb(34, 34, 38).scale((if d2 - d1 < 0.05 { 0.6 } else { 1.0 + 0.4 * unit(id) }) * gloss)
        }),
        "wool" => solid(s, |x, y| wool(x, y, rgb(236, 236, 236), 100)),
        "wool_red" => solid(s, |x, y| wool(x, y, rgb(190, 50, 46), 101)),
        "wool_blue" => solid(s, |x, y| wool(x, y, rgb(54, 76, 170), 102)),
        "wool_yellow" => solid(s, |x, y| wool(x, y, rgb(240, 200, 60), 103)),
        "glass" => paint(s, glass),
        "glass_red" => solid(s, |x, y| stained(x, y, rgb(170, 50, 50))),
        "glass_blue" => solid(s, |x, y| stained(x, y, rgb(60, 90, 180))),
        "glass_green" => solid(s, |x, y| stained(x, y, rgb(70, 150, 70))),
        "glass_yellow" => solid(s, |x, y| stained(x, y, rgb(210, 180, 60))),
        "snow" => solid(s, |x, y| {
            let sparkle = if hash((x * 64.0) as u32, (y * 64.0) as u32, 104) % 97 == 0 { 1.12 } else { 1.0 };
            rgb(238, 244, 252).scale((0.92 + 0.08 * fbm(x, y, 4, 4, 105)) * sparkle)
        }),
        "terracotta" => solid(s, |x, y| rgb(176, 102, 72).scale(0.88 + 0.16 * fbm(x, y, 4, 4, 106) + 0.04 * (y * 5.0 * std::f32::consts::TAU).sin())),
        "salt_block" => solid(s, |x, y| {
            let (d1, d2, id) = worley(x, y, 6, 107);
            rgb(236, 232, 226).scale(if d2 - d1 < 0.04 { 0.82 } else { 0.92 + 0.1 * unit(id) - 0.08 * d1 })
        }),
        "ash" => solid(s, |x, y| rgb(120, 118, 116).scale(0.85 + 0.25 * fbm(x, y, 8, 3, 108) - if fbm(x, y, 32, 1, 109) > 0.72 { 0.2 } else { 0.0 })),
        "peat" => solid(s, |x, y| rgb(70, 50, 34).scale(0.8 + 0.35 * fbm(x * 2.0, y, 4, 4, 110))),
        "glowstone" => solid(s, |x, y| {
            let (d1, d2, id) = worley(x, y, 5, 111);
            if d2 - d1 < 0.05 { rgb(120, 80, 30) } else { rgb(250, 210, 110).scale(0.75 + 0.3 * unit(id) + 0.25 * (1.0 - d1)) }
        }),
        "magma" => solid(s, |x, y| {
            let (d1, d2, _) = worley(x, y, 5, 112);
            if d2 - d1 < 0.07 { rgb(255, 140, 30).scale(1.0 - (d2 - d1) * 6.0) } else { rgb(80, 24, 18).scale(0.8 + 0.4 * fbm(x, y, 8, 2, 113) + 0.3 * d1) }
        }),
        "bookshelf" => solid(s, |x, y| bookshelf(x, y, 114)),
        "pumpkin_side" => solid(s, |x, y| ribbed(x, y, rgb(226, 132, 30), 4.0, 115)),
        "pumpkin_top" => solid(s, |x, y| {
            let (dx, dy) = (x - 0.5, y - 0.5);
            if dx * dx + dy * dy < 0.008 { rgb(90, 110, 40) } else { ribbed((dx.atan2(dy) / std::f32::consts::TAU).rem_euclid(1.0), y, rgb(226, 132, 30), 8.0, 116) }
        }),
        "melon_side" => solid(s, |x, y| ribbed(x, y, rgb(110, 160, 50), 5.0, 117).lerp(rgb(160, 200, 80), 0.15 * fbm(x, y, 8, 2, 118))),
        "melon_top" => solid(s, |x, y| ribbed(x, y, rgb(110, 160, 50), 5.0, 119)),
        "cactus_side" => solid(s, |x, y| {
            let c = ribbed(x, y, rgb(70, 140, 60), 4.0, 120);
            let spine = hash((x * 16.0) as u32, (y * 16.0) as u32, 121) % 23 == 0;
            if spine { rgb(230, 230, 190) } else { c }
        }),
        "cactus_top" => solid(s, |x, y| {
            let edge = x.min(y).min(1.0 - x).min(1.0 - y);
            rgb(80, 150, 66).scale(if edge < 0.06 { 0.7 } else { 0.9 + 0.15 * fbm(x, y, 8, 2, 122) })
        }),
        "polished_granite" => solid(s, |x, y| {
            let edge = x.min(y).min(1.0 - x).min(1.0 - y);
            stone(x, y, rgb(170, 116, 92), 123).scale(if edge < 0.03 { 0.75 } else { 1.05 })
        }),
        "polished_marble" => solid(s, |x, y| {
            let edge = x.min(y).min(1.0 - x).min(1.0 - y);
            let vein = (((x + y) * 3.0 + fbm(x, y, 3, 5, 124) * 2.5) * std::f32::consts::TAU).sin().abs();
            rgb(240, 238, 232).scale(if edge < 0.03 { 0.8 } else if vein < 0.05 { 0.78 } else { 0.98 })
        }),
        "sandstone_bricks" => solid(s, |x, y| {
            let row = (y * 4.0).floor();
            let fy = y * 4.0 - row;
            let off = if row as i32 % 2 == 0 { 0.0 } else { 0.25 };
            let bx = ((x + off) * 2.0).fract();
            if fy < 0.08 || bx < 0.04 { rgb(170, 150, 100) } else { sand(x, y, rgb(222, 205, 150), 125).scale(if fy < 0.16 { 1.08 } else { 1.0 }) }
        }),
        "iskrit_block" => solid(s, |x, y| gem(x, y, rgb(230, 60, 160), 126)),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hd_tiles_have_the_size_asked_and_tile_seamlessly() {
        for name in ["stone", "grass_top", "planks", "oak_leaves", "cobblestone", "iron_ore"] {
            let img = block(name, 64).expect(name);
            assert_eq!((img.width, img.height), (64, 64));
            // Opposite edges match closely (seamless tiling).
            let diff: f32 = (0..64)
                .map(|i| {
                    let a = img.get(0, i);
                    let b = img.get(63, i);
                    (0..3).map(|c| (a[c] as f32 - b[c] as f32).abs()).sum::<f32>()
                })
                .sum::<f32>()
                / 64.0;
            assert!(diff < 120.0, "{name}: left and right edges differ by {diff}");
        }
        assert!(block("water", 64).is_none(), "animated water keeps the upscale");
    }
}

#[cfg(test)]
mod preview {
    /// Writes the Strike Arena tiles as raw RGBA next to each other (look at them with a viewer):
    /// `cargo test -p wolfcraft-assets --lib preview -- --ignored`
    #[test]
    #[ignore]
    fn dump_arena_tiles() {
        let names = ["stone_bricks", "bricks", "smooth_stone", "planks", "cobblestone", "baseplate"];
        super::set_dust(std::env::var("DUST").is_ok());
        let mut out = Vec::new();
        for n in names {
            let img = super::block(n, 64).unwrap();
            out.push((img.width, img.height, img.pixels.clone()));
        }
        let (w, h) = (out[0].0 as usize, out[0].1 as usize);
        // 3 columns x 2 rows, each tile shown 2x2 tiled to check the seams.
        let mut raw = vec![0u8; 3 * w * 2 * 2 * h * 2 * 4];
        for (i, (_, _, d)) in out.iter().enumerate() {
            let (cx, cy) = (i % 3, i / 3);
            for ty in 0..2 {
                for tx in 0..2 {
                    for y in 0..h {
                        for x in 0..w {
                            let dx = (cx * 2 + tx) * w + x;
                            let dy = (cy * 2 + ty) * h + y;
                            let o = (dy * 3 * w * 2 + dx) * 4;
                            raw[o..o + 4].copy_from_slice(&d[(y * w + x) * 4..(y * w + x) * 4 + 4]);
                        }
                    }
                }
            }
        }
        std::fs::write("/tmp/arena_tiles.rgba", raw).unwrap();
        println!("{} {}", 3 * w * 2, 2 * h * 2);
    }
}
