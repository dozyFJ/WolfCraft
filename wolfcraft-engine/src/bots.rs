//! Strike Arena bots: shooters that fight each other and the player (a CS-style match).
//!
//! Two modes: `Teams` (the player and bots on one side against bots on the other) and
//! `FreeForAll` (everyone against everyone). Bots hit by chance (worse with distance and when
//! the target moves), die at 0 HP and come back after a few seconds. The game draws them with the
//! player model, so they carry a gun and skin like a player.

use crate::physics::{Body, MoveInput, Voxels, step, up_at};
use crate::planet::splitmix;
use glam::DVec3;

/// Bot (and player) health in the game's HP units (the player has 20).
pub const BOT_HP: f32 = 20.0;
/// Seconds a dead bot waits before it comes back.
const RESPAWN: f32 = 4.0;
/// Kills that win a match.
pub const WIN_SCORE: u32 = 25;
const EYE: f64 = 1.5;
const SIGHT: f64 = 48.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// The player's team against the other team.
    Teams,
    /// Every one for themselves.
    FreeForAll,
}

/// Weapon of a bot: model id (as `Held::Gun`), damage per hit, seconds between shots, accuracy.
#[derive(Clone, Copy, Debug)]
pub struct BotGun {
    pub model: u8,
    pub damage: f32,
    pub cooldown: f32,
    pub accuracy: f32,
}

const GUNS: [BotGun; 4] = [
    BotGun { model: 3, damage: 2.2, cooldown: 0.34, accuracy: 0.70 },
    BotGun { model: 2, damage: 3.0, cooldown: 0.55, accuracy: 0.62 },
    BotGun { model: 4, damage: 5.0, cooldown: 1.1, accuracy: 0.50 },
    BotGun { model: 5, damage: 9.0, cooldown: 1.8, accuracy: 0.55 },
];

const NAMES: [&str; 12] = ["Волк", "Тень", "Рекс", "Ястреб", "Сокол", "Барс", "Кобра", "Гриф", "Лис", "Бык", "Ворон", "Рысь"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Player,
    Bot(usize),
}

#[derive(Clone, Debug)]
pub struct Bot {
    pub name: String,
    pub team: u8,
    pub body: Body,
    pub heading: DVec3,
    pub hp: f32,
    pub skin: u8,
    pub alive: bool,
    pub gun: BotGun,
    /// Walk cycle phase and how much the legs swing (0..1).
    pub phase: f32,
    pub amount: f32,
    /// 1 right after a shot, fades to 0 (arm swing, muzzle flash).
    pub attack: f32,
    pub kills: u32,
    pub deaths: u32,
    cd: f32,
    think: f32,
    aim: f32,
    strafe: f64,
    strafe_t: f32,
    target: Option<Target>,
    respawn: f32,
    slot: usize,
    /// Next waypoint on the way to an enemy that cannot be seen, and when to pick it again.
    hop: Option<DVec3>,
    hop_t: f32,
}

/// A shot for the game to draw (tracer) and play.
#[derive(Clone, Copy, Debug)]
pub struct Tracer {
    pub from: DVec3,
    pub to: DVec3,
    pub hit: bool,
}

/// What happened in one update.
#[derive(Default, Debug)]
pub struct BotEvents {
    /// Bots that shot the player: (bot index, damage).
    pub player_hits: Vec<(usize, f32)>,
    pub tracers: Vec<Tracer>,
    /// Kill feed lines: "Волк убил Рекс".
    pub feed: Vec<String>,
    /// The match ended: the winner's name or team.
    pub winner: Option<String>,
}

pub struct BotMatch {
    pub mode: Mode,
    pub bots: Vec<Bot>,
    pub player_team: u8,
    /// Kills per team (Teams mode).
    pub score: [u32; 2],
    pub player_kills: u32,
    pub player_deaths: u32,
    center: DVec3,
    /// The map's two axes along the ground (local `di` and `dj`).
    axes: (DVec3, DVec3),
    nav: crate::arena::Nav,
    rng: u64,
    /// The next bot to be heard/seen shooting in a Teams game is not needed; kept for tests.
    pub elapsed: f32,
}

fn tangent(v: DVec3, up: DVec3) -> DVec3 {
    v - up * v.dot(up)
}

fn line_clear(world: &impl Voxels, a: DVec3, b: DVec3) -> bool {
    let d = b - a;
    let n = (d.length() / 0.5).ceil().max(1.0) as i32;
    (1..n).all(|i| !world.block_at_world(a + d * (i as f64 / n as f64)).is_solid())
}

impl BotMatch {
    /// A new match around `center` (the player's spawn, feet position).
    pub fn new(mode: Mode, center: DVec3, seed: u64) -> Self {
        let up = up_at(center);
        let helper = if up.y.abs() < 0.9 { DVec3::Y } else { DVec3::X };
        let a = tangent(helper, up).normalize();
        Self::with_axes(mode, center, a, up.cross(a), seed)
    }

    /// A match on the map whose middle is `center` and whose long side runs along `a`
    /// (`b` across), both along the ground.
    pub fn with_axes(mode: Mode, center: DVec3, a: DVec3, b: DVec3, seed: u64) -> Self {
        let up = up_at(center);
        let (a, b) = (tangent(a, up).normalize_or_zero(), tangent(b, up).normalize_or_zero());
        let mut m = Self { mode, bots: Vec::new(), player_team: 0, score: [0, 0], player_kills: 0, player_deaths: 0, center, axes: (a, b), nav: crate::arena::Nav::new(), rng: splitmix(seed ^ 0xB075), elapsed: 0.0 };
        let (n, per_team) = match mode {
            // The player plus 4 allies against 5.
            Mode::Teams => (9, 5),
            Mode::FreeForAll => (7, 0),
        };
        for i in 0..n {
            let team = if mode == Mode::Teams { if i < per_team - 1 { 0 } else { 1 } } else { i as u8 };
            // 6 = special forces (SWAT), 7 = terrorists.
            let skin = if mode == Mode::Teams { if team == 0 { 6 } else { 7 } } else { 6 + (i % 2) as u8 };
            let gun = GUNS[(m.rand() * GUNS.len() as f64) as usize % GUNS.len()];
            let up = up_at(center);
            m.bots.push(Bot {
                name: NAMES[i % NAMES.len()].to_string(),
                team,
                body: Body::new(center),
                heading: tangent(DVec3::Y, up).normalize_or_zero(),
                hp: BOT_HP,
                skin,
                alive: true,
                gun,
                phase: 0.0,
                amount: 0.0,
                attack: 0.0,
                kills: 0,
                deaths: 0,
                cd: 1.0,
                think: 0.0,
                aim: 0.0,
                strafe: 1.0,
                strafe_t: 0.0,
                target: None,
                respawn: 0.0,
                slot: i,
                hop: None,
                hop_t: 0.0,
            });
            let at = m.spawn_point(i, team);
            m.bots[i].body = Body::new(at);
        }
        m
    }

    fn rand(&mut self) -> f64 {
        self.rng = splitmix(self.rng);
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    fn basis(&self) -> (DVec3, DVec3, DVec3) {
        (self.axes.0, self.axes.1, up_at(self.center))
    }

    /// Map position (di, dj) as a point a little above the floor.
    fn at_local(&self, di: f64, dj: f64, lift: f64) -> DVec3 {
        let (a, b, up) = self.basis();
        self.center + a * di + b * dj + up * lift
    }

    fn to_local(&self, p: DVec3) -> (f64, f64) {
        let (a, b, _) = self.basis();
        ((p - self.center).dot(a), (p - self.center).dot(b))
    }

    /// A spawn spot: teams at their own ends of the map (spread across the base), free-for-all
    /// at fixed open places all over the map.
    fn spawn_point(&mut self, slot: usize, team: u8) -> DVec3 {
        const FFA: [(f64, f64); 8] = [(-29.0, 6.0), (29.0, -6.0), (-10.0, 14.0), (10.0, -14.0), (14.0, 15.0), (-14.0, -15.0), (16.0, 0.0), (0.0, -3.0)];
        let (di, dj) = match self.mode {
            Mode::Teams => {
                let end = if team == 0 { -1.0 } else { 1.0 };
                (end * (crate::arena::BASE + self.rand() * 2.0), (self.rand() - 0.5) * 18.0)
            }
            Mode::FreeForAll => FFA[slot % FFA.len()],
        };
        self.at_local(di, dj, 2.5)
    }

    /// Where the player (re)appears: in the own base (Teams) or in the middle lane (free-for-all).
    pub fn player_spawn(&self) -> Option<DVec3> {
        Some(match self.mode {
            Mode::Teams => self.at_local(-crate::arena::BASE, 0.0, 1.5),
            Mode::FreeForAll => self.at_local(-16.0, 0.0, 1.5),
        })
    }

    /// Target centres for the player's bullets, aligned with `bots` (dead ones far away).
    pub fn centres(&self) -> Vec<DVec3> {
        self.bots.iter().map(|b| if b.alive { b.body.pos + up_at(b.body.pos) * 0.9 } else { DVec3::splat(1.0e12) }).collect()
    }

    fn is_enemy(&self, a: usize, b: usize) -> bool {
        a != b && (self.mode == Mode::FreeForAll || self.bots[a].team != self.bots[b].team)
    }

    /// A player's bullet hit bot `i`. Returns Some(kill line) when it died; teammates are immune.
    pub fn hit_by_player(&mut self, i: usize, damage: f32, name: &str) -> Option<Option<String>> {
        let b = self.bots.get_mut(i)?;
        if !b.alive || (self.mode == Mode::Teams && b.team == self.player_team) {
            return None;
        }
        b.hp -= damage;
        if b.hp > 0.0 {
            return Some(None);
        }
        b.alive = false;
        b.deaths += 1;
        b.respawn = RESPAWN;
        let line = format!("{name} убил {}", b.name);
        self.player_kills += 1;
        if self.mode == Mode::Teams {
            self.score[self.player_team as usize] += 1;
        }
        Some(Some(line))
    }

    /// A blast of the player's (rocket, grenade, dynamite): every bot within `radius` takes damage
    /// that fades with distance. Returns the kill lines.
    pub fn blast(&mut self, at: DVec3, radius: f64, damage: f32, name: &str) -> Vec<String> {
        let mut lines = Vec::new();
        for i in 0..self.bots.len() {
            if !self.bots[i].alive {
                continue;
            }
            let d = (self.bots[i].body.pos + up_at(self.bots[i].body.pos) * 0.9 - at).length();
            if d > radius {
                continue;
            }
            let dmg = damage * (1.0 - (d / radius) as f32 * 0.7);
            if let Some(Some(l)) = self.hit_by_player(i, dmg, name) {
                lines.push(l);
            }
        }
        lines
    }

    /// The player died to bot `by` (if known).
    pub fn player_died(&mut self, by: Option<usize>, name: &str) -> Option<String> {
        self.player_deaths += 1;
        let by = by?;
        let b = self.bots.get_mut(by)?;
        b.kills += 1;
        if self.mode == Mode::Teams {
            self.score[b.team as usize] += 1;
        }
        Some(format!("{} убил {name}", b.name))
    }

    /// Score line for the HUD.
    pub fn score_line(&self) -> String {
        match self.mode {
            Mode::Teams => format!("Спецназ {} : {} Террористы   ·   до {}", self.score[self.player_team as usize], self.score[1 - self.player_team as usize], WIN_SCORE),
            Mode::FreeForAll => {
                let best = self.bots.iter().map(|b| b.kills).max().unwrap_or(0).max(self.player_kills);
                format!("Ваши: {}   ·   лидер: {}   ·   до {}", self.player_kills, best, WIN_SCORE)
            }
        }
    }

    /// Starts the match over (scores, everyone back to full health).
    pub fn reset(&mut self) {
        self.score = [0, 0];
        self.player_kills = 0;
        self.player_deaths = 0;
        for i in 0..self.bots.len() {
            let team = self.bots[i].team;
            let at = self.spawn_point(i, team);
            let b = &mut self.bots[i];
            b.hp = BOT_HP;
            b.alive = true;
            b.kills = 0;
            b.deaths = 0;
            b.body = Body::new(at);
            b.target = None;
        }
    }

    fn winner(&self) -> Option<String> {
        match self.mode {
            Mode::Teams => {
                let me = self.score[self.player_team as usize];
                let they = self.score[1 - self.player_team as usize];
                if me >= WIN_SCORE {
                    Some("Победа вашей команды!".into())
                } else if they >= WIN_SCORE {
                    Some("Победила команда соперников".into())
                } else {
                    None
                }
            }
            Mode::FreeForAll => {
                if self.player_kills >= WIN_SCORE {
                    Some("Вы победили!".into())
                } else {
                    self.bots.iter().find(|b| b.kills >= WIN_SCORE).map(|b| format!("Победил {}", b.name))
                }
            }
        }
    }

    /// Advances every bot. `player` is the player's feet position, `player_alive` whether they
    /// can be shot.
    pub fn update(&mut self, world: &impl Voxels, player: DVec3, player_alive: bool, dt: f32) -> BotEvents {
        let mut ev = BotEvents::default();
        self.elapsed += dt;
        let dtd = dt as f64;
        // Respawns first.
        for i in 0..self.bots.len() {
            if !self.bots[i].alive {
                self.bots[i].respawn -= dt;
                if self.bots[i].respawn <= 0.0 {
                    let team = self.bots[i].team;
                    let at = self.spawn_point(self.bots[i].slot, team);
                    let b = &mut self.bots[i];
                    b.alive = true;
                    b.hp = BOT_HP;
                    b.body = Body::new(at);
                    b.target = None;
                    b.cd = 1.0;
                }
            }
        }
        let positions: Vec<(DVec3, bool)> = self.bots.iter().map(|b| (b.body.pos, b.alive)).collect();
        for i in 0..self.bots.len() {
            if !self.bots[i].alive {
                continue;
            }
            let up = up_at(self.bots[i].body.pos);
            let me = positions[i].0;
            let eye = me + up * EYE;
            // Pick a target every ~0.35 s: the nearest visible enemy, else the nearest at all.
            self.bots[i].think -= dt;
            if self.bots[i].think <= 0.0 {
                self.bots[i].think = 0.3 + self.rand() as f32 * 0.15;
                let mut best: Option<(Target, f64, bool)> = None;
                let mut consider = |t: Target, pos: DVec3, best: &mut Option<(Target, f64, bool)>| {
                    let d = (pos - me).length();
                    let seen = d < SIGHT && line_clear(world, eye, pos + up_at(pos) * EYE);
                    let better = match best {
                        None => true,
                        Some((_, bd, bs)) => (seen && !*bs) || (seen == *bs && d < *bd),
                    };
                    if better {
                        *best = Some((t, d, seen));
                    }
                };
                for j in 0..positions.len() {
                    if positions[j].1 && self.is_enemy(i, j) {
                        consider(Target::Bot(j), positions[j].0, &mut best);
                    }
                }
                if player_alive && (self.mode == Mode::FreeForAll || self.bots[i].team != self.player_team) {
                    consider(Target::Player, player, &mut best);
                }
                let prev = self.bots[i].target;
                self.bots[i].target = best.map(|b| b.0);
                if prev != self.bots[i].target {
                    // A new target: a short moment to take aim.
                    self.bots[i].aim = 0.35 + self.rand() as f32 * 0.35;
                }
            }
            let Some(target) = self.bots[i].target else { continue };
            let tpos = match target {
                Target::Player => player,
                Target::Bot(j) => positions[j].0,
            };
            let to = tangent(tpos - me, up);
            let dist = (tpos - me).length();
            let seen = dist < SIGHT && line_clear(world, eye, tpos + up_at(tpos) * EYE);
            let dir = to.normalize_or_zero();
            // Movement: close in until a fighting distance, then circle-strafe; back off when too close.
            self.bots[i].strafe_t -= dt;
            if self.bots[i].strafe_t <= 0.0 {
                self.bots[i].strafe_t = 0.7 + self.rand() as f32 * 1.3;
                self.bots[i].strafe = if self.rand() < 0.5 { 1.0 } else { -1.0 };
            }
            let side = up.cross(dir) * self.bots[i].strafe;
            // An enemy behind a wall: walk the map's waypoints towards it.
            self.bots[i].hop_t -= dt;
            if seen {
                self.bots[i].hop = None;
            } else if self.bots[i].hop_t <= 0.0 {
                self.bots[i].hop_t = 0.25;
                let (a, b, _) = self.basis();
                let h = self.nav.hop(self.to_local(me), self.to_local(tpos));
                self.bots[i].hop = Some(self.center + a * h.0 + b * h.1);
            }
            let chase = match (seen, self.bots[i].hop) {
                (false, Some(h)) => tangent(h - me, up).normalize_or_zero(),
                _ => dir,
            };
            let wish = if !seen || dist > 18.0 {
                chase
            } else if dist < 6.0 {
                -dir * 0.7 + side * 0.7
            } else {
                side
            };
            let wish = wish.normalize_or_zero();
            let before = self.bots[i].body.pos;
            step(world, &mut self.bots[i].body, &MoveInput { wish, speed: 4.6, jump: false, up: false, down: false }, dtd);
            let moved = (self.bots[i].body.pos - before).length() / dtd.max(1e-6);
            if wish.length_squared() > 0.0 && self.bots[i].body.on_ground && moved < 1.2 {
                self.bots[i].body.vel += up * 7.5;
                self.bots[i].body.on_ground = false;
            }
            let face = if seen { dir } else { chase };
            if face.length_squared() > 0.1 {
                self.bots[i].heading = face;
            }
            let b = &mut self.bots[i];
            let moving = wish.length_squared() > 0.0;
            b.amount += ((moving as i32 as f32) - b.amount) * (1.0 - (-8.0 * dt).exp());
            b.phase += 8.0 * dt * b.amount;
            b.attack = (b.attack - dt * 4.0).max(0.0);
            b.cd -= dt;
            b.aim -= dt;
            if !(seen && b.cd <= 0.0 && b.aim <= 0.0 && dist < 44.0) {
                continue;
            }
            // Shoot: accuracy falls with distance and with a moving target.
            let gun = b.gun;
            b.cd = gun.cooldown * (1.2 + 0.0) + 0.1;
            b.attack = 1.0;
            let from = eye;
            let tcentre = tpos + up_at(tpos) * 0.9;
            let moving_target = match target {
                Target::Player => 0.0,
                Target::Bot(j) => self.bots[j].amount as f64 * 0.12,
            };
            let p = (gun.accuracy as f64 - dist * 0.011 - moving_target).clamp(0.08, 0.85);
            let hit = self.rand() < p;
            let end = if hit { tcentre } else { tcentre + (up.cross(dir) * (self.rand() - 0.5) + up * (self.rand() - 0.3)) * 3.0 };
            ev.tracers.push(Tracer { from, to: end, hit });
            if !hit {
                continue;
            }
            match target {
                Target::Player => ev.player_hits.push((i, gun.damage)),
                Target::Bot(j) => {
                    if self.bots[j].alive {
                        self.bots[j].hp -= gun.damage;
                        if self.bots[j].hp <= 0.0 {
                            self.bots[j].alive = false;
                            self.bots[j].deaths += 1;
                            self.bots[j].respawn = RESPAWN;
                            self.bots[i].kills += 1;
                            if self.mode == Mode::Teams {
                                let t = self.bots[i].team as usize;
                                self.score[t] += 1;
                            }
                            ev.feed.push(format!("{} убил {}", self.bots[i].name, self.bots[j].name));
                        }
                    }
                }
            }
        }
        ev.winner = self.winner();
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> crate::physics::tests::Ball {
        crate::physics::tests::Ball::new(60.0)
    }

    #[test]
    fn team_match_has_two_sides_and_ffa_has_singles() {
        let c = DVec3::Y * 61.0;
        let t = BotMatch::new(Mode::Teams, c, 1);
        assert_eq!(t.bots.iter().filter(|b| b.team == 0).count(), 4);
        assert_eq!(t.bots.iter().filter(|b| b.team == 1).count(), 5);
        let f = BotMatch::new(Mode::FreeForAll, c, 1);
        let mut teams: Vec<u8> = f.bots.iter().map(|b| b.team).collect();
        teams.dedup();
        assert_eq!(teams.len(), f.bots.len());
    }

    #[test]
    fn bots_fight_each_other_and_scores_move() {
        let w = world();
        let mut m = BotMatch::new(Mode::Teams, DVec3::Y * 60.0, 7);
        for _ in 0..(60 * 90) {
            // No player around: the player is far away and dead.
            m.update(&w, DVec3::Y * 500.0, false, 1.0 / 30.0);
            if m.score[0] + m.score[1] > 0 {
                break;
            }
        }
        assert!(m.score[0] + m.score[1] > 0, "bots must kill each other");
    }

    #[test]
    fn teammates_do_not_take_player_bullets_and_enemies_die() {
        let mut m = BotMatch::new(Mode::Teams, DVec3::Y * 60.0, 3);
        let ally = m.bots.iter().position(|b| b.team == 0).unwrap();
        let foe = m.bots.iter().position(|b| b.team == 1).unwrap();
        assert!(m.hit_by_player(ally, 100.0, "Я").is_none());
        assert!(m.bots[ally].alive);
        let r = m.hit_by_player(foe, 100.0, "Я");
        assert!(matches!(r, Some(Some(_))));
        assert!(!m.bots[foe].alive && m.player_kills == 1 && m.score[0] == 1);
        assert!(m.centres()[foe].length() > 1.0e11);
    }

    #[test]
    fn a_dead_bot_comes_back() {
        let w = world();
        let mut m = BotMatch::new(Mode::FreeForAll, DVec3::Y * 60.0, 5);
        m.hit_by_player(0, 100.0, "Я");
        assert!(!m.bots[0].alive);
        for _ in 0..200 {
            m.update(&w, DVec3::Y * 500.0, false, 1.0 / 30.0);
        }
        assert!(m.bots[0].alive && m.bots[0].hp > 0.0);
    }

    #[test]
    fn bots_shoot_the_player_in_the_open() {
        let w = world();
        let mut m = BotMatch::new(Mode::FreeForAll, DVec3::Y * 60.0, 11);
        let mut hits = 0;
        for _ in 0..(30 * 30) {
            let ev = m.update(&w, DVec3::Y * 60.0, true, 1.0 / 30.0);
            hits += ev.player_hits.len();
        }
        assert!(hits > 0, "bots must hit the player sometimes");
    }
}
