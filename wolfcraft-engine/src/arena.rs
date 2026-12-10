//! «Форпост»: the Strike Arena map and the walking graph the bots use on it.
//!
//! A long rectangle with a base at each end and three lanes between them: a narrow middle
//! lane with a pillar and a window, and two side lanes, one with a raised platform
//! ("позиция") at each end and a covered tunnel along the outer wall. The whole map is
//! point-symmetric (turn it half a circle and it is the same), so neither team has the better side.
//!
//! Coordinates are local: `di` runs from base to base, `dj` across, `dk` up from the floor.

use crate::block::Block;
use crate::props::PropKind;
use std::collections::{HashMap, HashSet};

/// Half length (bases at both ends) and half width of the playable area.
pub const LEN: i32 = 32;
pub const WID: i32 = 21;
/// Where the teams start (local `di`), and the dividers' doors.
pub const BASE: f64 = 29.0;

type Map = HashMap<(i32, i32, i32), Block>;

fn put(m: &mut Map, di: i32, dj: i32, dk: i32, b: Block) {
    m.insert((di, dj, dk), b);
}

/// Puts a box and its half-turn twin.
fn fill(m: &mut Map, d: (i32, i32), j: (i32, i32), k: (i32, i32), b: Block) {
    for di in d.0..=d.1 {
        for dj in j.0..=j.1 {
            for dk in k.0..=k.1 {
                put(m, di, dj, dk, b);
                put(m, -di, -dj, dk, b);
            }
        }
    }
}

fn blocks() -> Map {
    use Block as B;
    let mut m = Map::new();
    // Outer wall, 7 high.
    for di in -(LEN + 1)..=(LEN + 1) {
        for dj in -(WID + 1)..=(WID + 1) {
            if di.abs() == LEN + 1 || dj.abs() == WID + 1 {
                for dk in 0..=6 {
                    put(&mut m, di, dj, dk, if dk == 6 { B::SmoothStone } else { B::StoneBricks });
                }
            }
        }
    }
    // Dividers between the middle lane and the side lanes, with two doors and a window.
    fill(&mut m, (-22, 22), (5, 6), (0, 2), B::StoneBricks);
    fill(&mut m, (-22, 22), (5, 6), (3, 3), B::SmoothStone);
    fill(&mut m, (-14, -12), (5, 6), (0, 2), B::Air);
    fill(&mut m, (12, 14), (5, 6), (0, 2), B::Air);
    fill(&mut m, (-1, 1), (5, 6), (1, 2), B::Air);
    // Base cover.
    fill(&mut m, (-28, -27), (12, 13), (0, 1), B::OakPlanks);
    fill(&mut m, (-28, -27), (-12, -11), (0, 1), B::OakPlanks);
    fill(&mut m, (-26, -26), (-3, 3), (0, 1), B::Bricks);
    // Middle: a pillar and two boxes.
    fill(&mut m, (-1, 1), (-1, 1), (0, 2), B::Cobblestone);
    fill(&mut m, (-1, 1), (-1, 1), (3, 3), B::SmoothStone);
    fill(&mut m, (8, 9), (0, 1), (0, 1), B::OakPlanks);
    // Side lane: the site with its platform and steps, boxes, a low wall, a pillar.
    fill(&mut m, (20, 24), (14, 18), (0, 0), B::Cobblestone);
    fill(&mut m, (20, 24), (14, 18), (1, 1), B::SmoothStone);
    fill(&mut m, (19, 19), (15, 17), (0, 0), B::Cobblestone);
    fill(&mut m, (16, 17), (10, 11), (0, 1), B::OakPlanks);
    fill(&mut m, (27, 28), (19, 20), (0, 1), B::OakPlanks);
    fill(&mut m, (27, 29), (14, 14), (0, 0), B::Bricks);
    fill(&mut m, (-14, -13), (12, 13), (0, 1), B::OakPlanks);
    fill(&mut m, (-6, -6), (14, 18), (0, 1), B::Bricks);
    fill(&mut m, (4, 4), (12, 12), (0, 2), B::Cobblestone);
    fill(&mut m, (9, 10), (19, 20), (0, 1), B::OakPlanks);
    // Covered tunnel along the outer wall.
    fill(&mut m, (-24, -12), (17, 21), (3, 3), B::SmoothStone);
    fill(&mut m, (-24, -12), (16, 16), (0, 2), B::StoneBricks);
    fill(&mut m, (-19, -18), (16, 16), (0, 2), B::Air);
    m.retain(|_, b| *b != Block::Air);
    // Props block their footprint with invisible solid cells, so walking, bullets and the bots'
    // walking graph all see them like any other obstacle.
    for (kind, di, dj, yaw, _) in props() {
        for (x, z, y) in kind.footprint(yaw) {
            m.entry((di + x, dj + z, y)).or_insert(Block::Collider);
        }
    }
    m
}

/// The props standing on the map: (kind, di, dj, quarter-turns, tint). Every prop has a twin
/// turned half a circle, like the rest of the map.
pub fn props() -> Vec<(PropKind, i32, i32, u8, u8)> {
    use PropKind::*;
    #[rustfmt::skip]
    let half: &[(PropKind, i32, i32, u8, u8)] = &[
        // Cars parked in the bases and one wrecked across the middle lane.
        (Car, -24, -9, 0, 0), (Car, -23, 9, 0, 2), (Car, -8, -3, 1, 1),
        // Containers and a tank farm in the side lanes.
        (Container, 12, 16, 1, 0), (Container, -2, -17, 1, 1), (Tank, 3, -16, 0, 0), (Tank, 24, -8, 0, 0),
        // Sandbag positions and barrels for cover.
        (Sandbags, -18, 2, 0, 0), (Sandbags, 6, -3, 1, 0), (Sandbags, -26, -8, 1, 0), (Sandbags, 14, 8, 0, 0),
        (Barrel, -20, -3, 0, 0), (Barrel, -20, -2, 0, 1), (Barrel, -19, -3, 0, 2), (Barrel, 20, 4, 0, 3), (Barrel, 5, 15, 0, 1), (Barrel, 5, 16, 0, 0),
        (Barrel, -30, -18, 0, 0), (Barrel, -30, -17, 0, 2), (Barrel, -11, 10, 0, 3),
        // Trees and bushes along the outer wall, lamps along the lanes, cones at the doors.
        (Tree, -30, -14, 0, 0), (Tree, -30, 15, 0, 1), (Tree, -2, -20, 0, 2), (Tree, 14, 20, 0, 3),
        (Bush, -31, -13, 0, 0), (Bush, -31, 13, 0, 1), (Bush, -12, -20, 0, 2), (Bush, 8, 20, 0, 3), (Bush, 28, -20, 0, 1),
        (Lamp, -22, 4, 0, 0), (Lamp, -10, -4, 0, 0), (Lamp, 2, 4, 0, 0), (Lamp, -16, -19, 0, 0), (Lamp, 18, 8, 0, 0),
        (Cone, -15, 4, 0, 0), (Cone, -11, 4, 0, 0), (Cone, -11, 2, 0, 0),
    ];
    let mut v = Vec::new();
    for &(k, di, dj, yaw, tint) in half {
        v.push((k, di, dj, yaw, tint));
        v.push((k, -di, -dj, (yaw + 2) % 4, tint));
    }
    v
}

/// The map as (di, dj, dk, block) cells (no air).
pub fn layout() -> Vec<(i32, i32, i32, Block)> {
    let mut v: Vec<_> = blocks().into_iter().map(|((i, j, k), b)| (i, j, k, b)).collect();
    v.sort_by_key(|c| (c.0, c.1, c.2));
    v
}

/// Walking graph: waypoints and which pairs can walk straight to each other.
pub struct Nav {
    cols: HashMap<(i32, i32), u8>,
    pub nodes: Vec<(f64, f64)>,
    adj: Vec<Vec<(usize, f64)>>,
}

impl Default for Nav {
    fn default() -> Self {
        Self::new()
    }
}

impl Nav {
    pub fn new() -> Self {
        let mut cols: HashMap<(i32, i32), u8> = HashMap::new();
        for ((di, dj, dk), _) in blocks() {
            if (0..4).contains(&dk) {
                *cols.entry((di, dj)).or_insert(0) |= 1 << dk;
            }
        }
        let mut nav = Self { cols, nodes: Vec::new(), adj: Vec::new() };
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for di in (-30..=30).step_by(5) {
            for dj in (-20..=20).step_by(5) {
                pts.push((di as f64, dj as f64));
            }
        }
        // Doors, the window side, the tunnel mouth.
        for (a, b) in [(-13.0, 3.0), (-13.0, 5.0), (-13.0, 8.0), (-19.0, 16.0), (-18.0, 16.0), (-19.0, 13.0), (-18.0, 13.0), (-22.0, 19.0), (-14.0, 19.0), (22.0, 11.0), (22.0, 20.0), (18.0, 14.0), (18.0, 18.0)] {
            pts.push((a, b));
            pts.push((-a, -b));
        }
        let mut seen: HashSet<(i64, i64)> = HashSet::new();
        for p in pts {
            if nav.free_f(p.0, p.1) && seen.insert(((p.0 * 2.0) as i64, (p.1 * 2.0) as i64)) {
                nav.nodes.push(p);
            }
        }
        let n = nav.nodes.len();
        nav.adj = vec![Vec::new(); n];
        for i in 0..n {
            for j in (i + 1)..n {
                let (a, b) = (nav.nodes[i], nav.nodes[j]);
                let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                if d <= 8.6 && nav.line_free(a, b) {
                    nav.adj[i].push((j, d));
                    nav.adj[j].push((i, d));
                }
            }
        }
        nav
    }

    /// A column is walkable: open to the head, or one block high (a step to jump).
    pub fn free(&self, di: i32, dj: i32) -> bool {
        if di.abs() > LEN || dj.abs() > WID {
            return false;
        }
        let m = self.cols.get(&(di, dj)).copied().unwrap_or(0);
        (m & 0b0111) == 0 || (m & 1 != 0 && m & 0b1110 == 0)
    }

    fn free_f(&self, x: f64, y: f64) -> bool {
        self.free(x.round() as i32, y.round() as i32)
    }

    /// A straight walk between two points crosses only walkable columns.
    pub fn line_free(&self, a: (f64, f64), b: (f64, f64)) -> bool {
        let d = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        let n = (d * 2.0).ceil().max(1.0) as i32;
        (0..=n).all(|i| {
            let t = i as f64 / n as f64;
            self.free_f(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        })
    }

    /// The waypoint nearest to `p` that can be walked to straight (else just the nearest).
    fn entry(&self, p: (f64, f64)) -> Option<usize> {
        let dist = |i: usize| (self.nodes[i].0 - p.0).powi(2) + (self.nodes[i].1 - p.1).powi(2);
        let mut order: Vec<usize> = (0..self.nodes.len()).collect();
        order.sort_by(|a, b| dist(*a).total_cmp(&dist(*b)));
        order.iter().copied().take(12).find(|i| self.line_free(p, self.nodes[*i])).or_else(|| order.first().copied())
    }

    /// Waypoints from `from` to `to` (shortest walk), or None when they are cut off.
    pub fn route(&self, from: (f64, f64), to: (f64, f64)) -> Option<Vec<(f64, f64)>> {
        let s = self.entry(from)?;
        let g = self.entry(to)?;
        let n = self.nodes.len();
        let mut dist = vec![f64::INFINITY; n];
        let mut prev = vec![usize::MAX; n];
        let mut done = vec![false; n];
        dist[s] = 0.0;
        for _ in 0..n {
            let mut u = usize::MAX;
            let mut best = f64::INFINITY;
            for i in 0..n {
                if !done[i] && dist[i] < best {
                    best = dist[i];
                    u = i;
                }
            }
            if u == usize::MAX || u == g {
                break;
            }
            done[u] = true;
            for &(v, w) in &self.adj[u] {
                if dist[u] + w < dist[v] {
                    dist[v] = dist[u] + w;
                    prev[v] = u;
                }
            }
        }
        if !dist[g].is_finite() {
            return None;
        }
        let mut path = vec![g];
        while *path.last().unwrap() != s {
            let p = prev[*path.last().unwrap()];
            if p == usize::MAX {
                return None;
            }
            path.push(p);
        }
        path.reverse();
        Some(path.into_iter().map(|i| self.nodes[i]).collect())
    }

    /// Where to walk next to get from `from` to `to`: straight when clear, else the furthest
    /// of the next few waypoints that can be reached straight.
    pub fn hop(&self, from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
        if self.line_free(from, to) {
            return to;
        }
        match self.route(from, to) {
            Some(path) => path.iter().take(5).rev().copied().find(|p| self.line_free(from, *p)).unwrap_or(path[0]),
            None => to,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_stand_clear_of_walls_spawns_and_each_other() {
        let structure: std::collections::HashSet<(i32, i32, i32)> = {
            let mut m = std::collections::HashSet::new();
            // Rebuild the structure without props: anything that is not a Collider.
            for (i, j, k, b) in layout() {
                if b != Block::Collider {
                    m.insert((i, j, k));
                }
            }
            m
        };
        let mut used = std::collections::HashSet::new();
        for (kind, di, dj, yaw, _) in props() {
            for (x, z, y) in kind.footprint(yaw) {
                let c = (di + x, dj + z, y);
                assert!(c.0.abs() < LEN && c.1.abs() < WID, "{kind:?} at {c:?} outside");
                assert!(!structure.contains(&c), "{kind:?} at {c:?} overlaps a wall or crate");
                assert!(used.insert(c), "{kind:?} at {c:?} overlaps another prop");
                // Nothing on the spawn strips.
                assert!(!(c.0.abs() >= 27 && c.1.abs() <= 10), "{kind:?} at {c:?} blocks a base spawn");
            }
        }
    }

    #[test]
    fn map_is_point_symmetric() {
        let m = blocks();
        for ((i, j, k), b) in &m {
            assert_eq!(m.get(&(-i, -j, *k)), Some(b), "no twin for {i} {j} {k}");
        }
    }

    #[test]
    fn bases_doors_and_sites_are_connected() {
        let nav = Nav::new();
        let spots = [(-29.0, 0.0), (29.0, 0.0), (-29.0, 9.0), (29.0, -9.0), (-10.0, 14.0), (10.0, -14.0), (-22.0, 19.0), (22.0, -19.0), (0.0, 3.0), (0.0, -3.0), (21.0, 12.0), (-21.0, -12.0), (-16.0, 0.0), (16.0, 0.0)];
        for a in spots {
            for b in spots {
                assert!(nav.route(a, b).is_some(), "no way from {a:?} to {b:?}");
            }
        }
        // A bot can really get from a base to the other (not only to a lane).
        let path = nav.route((-29.0, 0.0), (29.0, 0.0)).unwrap();
        for w in path.windows(2) {
            assert!(nav.line_free(w[0], w[1]));
        }
    }

    #[test]
    fn spawns_doors_and_window_are_where_they_should_be() {
        let nav = Nav::new();
        for dj in -9..=9 {
            assert!(nav.free(-29, dj) || nav.free(-30, dj), "base blocked at {dj}");
        }
        for (di, dj) in [(-13, 5), (-13, 6), (13, 5), (13, 6), (13, -5), (-13, -6)] {
            assert!(nav.free(di, dj), "door {di} {dj} is shut");
        }
        // The window is for looking through, not for walking.
        assert!(!nav.free(0, 5));
        // The pillar and the divider are solid.
        assert!(!nav.free(0, 0));
        assert!(!nav.free(5, 5));
        // Every wall block is inside the field.
        for (i, j, _, _) in layout() {
            assert!(i.abs() <= LEN + 1 && j.abs() <= WID + 1);
        }
    }

    /// `cargo test -p wolfcraft-engine --lib arena::tests::print_map -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_map() {
        let m = blocks();
        for dj in (-(WID + 1)..=(WID + 1)).rev() {
            let row: String = (-(LEN + 1)..=(LEN + 1))
                .map(|di| {
                    let h = (0..8).filter(|k| m.contains_key(&(di, dj, *k))).count();
                    match h {
                        0 => '.',
                        1 => '1',
                        2 => '2',
                        3 => '3',
                        _ => '#',
                    }
                })
                .collect();
            println!("{row}");
        }
    }
}
