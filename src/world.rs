//! The game world: every entity of a match and the fixed-step update order.
//! Systems live in their own modules as `impl World` blocks
//! (player.rs, snow.rs, building.rs, enemies.rs, projectiles.rs, combat.rs,
//! ultimate.rs, waves.rs, bosses/mouse_king.rs).

use crate::animation::ClipLibrary;
use crate::bosses::mouse_king::MouseKing;
use crate::building::Structure;
use crate::camera::GameCamera;
use crate::config::Balance;
use crate::enemies::Enemy;
use crate::ai::AiBrain;
use crate::input::PlayerCmd;
use crate::particles::Particles;
use crate::physics::Platform;
use crate::player::Player;
use crate::projectiles::Projectile;
use crate::snow::{Drift, Footprint, IceZone, RollBall};
use crate::ultimate::Ultimate;
use crate::waves::WaveDirector;
use macroquad::prelude::*;
use std::rc::Rc;

/// Width of the view at zoom 1 (world pixels).
pub const VIEW_W: f32 = 1280.0;
/// How far the co-op camera may zoom out to keep both heroes in view.
pub const MIN_GROUP_ZOOM: f32 = 0.72;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildKind {
    Wall,
    Tower,
    Snowman,
}

impl BuildKind {
    pub fn next(self) -> BuildKind {
        match self {
            BuildKind::Wall => BuildKind::Tower,
            BuildKind::Tower => BuildKind::Snowman,
            BuildKind::Snowman => BuildKind::Wall,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            BuildKind::Wall => "wall",
            BuildKind::Tower => "tower",
            BuildKind::Snowman => "snowman",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Victory,
    DefeatCastle,
    DefeatHero,
}

/// Short on-screen messages (localization keys).
#[derive(Clone, Debug)]
pub struct Banner {
    pub key: String,
    pub arg: String,
    pub t: f32,
    pub dur: f32,
    pub big: bool,
}

/// Telegraphed hazards (boss attacks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HazardKind {
    /// falling icicle: warning then drop
    Icicle,
    /// ground shockwave travelling in `dir`
    Shockwave,
    /// erupting ice spikes travelling along the ground
    SpikeLine,
    /// snow vortex that drifts and pushes
    Vortex,
    /// landing marker for the leap
    LandingMark,
}

#[derive(Clone, Copy, Debug)]
pub struct Hazard {
    pub kind: HazardKind,
    pub pos: Vec2,
    pub dir: f32,
    pub t: f32,
    pub warn: f32,
    pub life: f32,
    pub hit: bool,
    /// heroes already struck by this hazard (bit per player)
    pub mask: u8,
    pub speed: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Pickup {
    pub pos: Vec2,
    pub vel: Vec2,
    pub t: f32,
    pub kind: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub x: f32,
    pub hp: f32,
    pub alive: bool,
    pub shake: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct ToySoldier {
    pub x: f32,
    pub thaw: f32,
    pub hop: f32,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub kills: u32,
    pub built: u32,
    pub score: u32,
    pub shots: u32,
    pub ults: u32,
    pub rolls: u32,
    pub damage_taken: u32,
}

/// How a hero slot is set up at the start of a match.
#[derive(Clone, Copy, Debug)]
pub struct HeroSetup {
    pub character: u8,
    pub ai: bool,
}

pub struct World {
    pub bal: Balance,
    pub clips: Rc<ClipLibrary>,
    pub time: f32,
    /// one hero in solo, two in co-op (index 0 = player one)
    pub players: Vec<Player>,
    /// computer partners, aligned with `players`
    pub brains: Vec<Option<AiBrain>>,
    /// the audio should duck (an ultimate started)
    pub duck: bool,
    /// one-shot reward flashes (position, age)
    pub magic_bursts: Vec<(Vec2, f32)>,
    pub enemies: Vec<Enemy>,
    pub next_id: u32,
    pub structures: Vec<Structure>,
    pub projectiles: Vec<Projectile>,
    pub drifts: Vec<Drift>,
    pub ice: Vec<IceZone>,
    pub rolls: Vec<RollBall>,
    pub platforms: Vec<Platform>,
    pub obstacles: Vec<Obstacle>,
    pub hazards: Vec<Hazard>,
    pub pickups: Vec<Pickup>,
    pub footprints: Vec<Footprint>,
    pub toys: Vec<ToySoldier>,
    pub castle_hp: f32,
    pub castle_flash: f32,
    pub particles: Particles,
    pub cam: GameCamera,
    pub sfx: Vec<(&'static str, f32)>,
    pub banners: Vec<Banner>,
    pub stats: Stats,
    pub ult: Ultimate,
    pub boss: Option<MouseKing>,
    pub waves: WaveDirector,
    /// 0 calm … 1 great snowstorm
    pub storm: f32,
    pub storm_target: f32,
    pub wind: f32,
    pub outcome: Option<Outcome>,
    pub outcome_t: f32,
    pub sunrise: f32,
    pub effects: f32,
    pub frost_flash: f32,
    pub tutorial_active: bool,
    pub hint_cooldown: f32,
    pub shown_hints: Vec<&'static str>,
    pub castle_alarm: f32,
    /// Easter egg: the Karaganda sign has been found (flags turn sky-blue)
    pub kz_egg: bool,
    pub baursak_seen: bool,
}

impl World {
    pub fn new(
        bal: Balance,
        clips: Rc<ClipLibrary>,
        particle_cap: usize,
        effects: f32,
        tutorial: bool,
        heroes: &[HeroSetup],
    ) -> World {
        let g = bal.world.ground_y;
        let heroes: Vec<HeroSetup> = if heroes.is_empty() {
            vec![HeroSetup {
                character: 0,
                ai: false,
            }]
        } else {
            heroes.iter().take(2).copied().collect()
        };
        let players: Vec<Player> = heroes
            .iter()
            .enumerate()
            .map(|(i, h)| Player::new(&bal, &clips, vec2(760.0 - i as f32 * 130.0, g), i, h.character, h.ai))
            .collect();
        let brains = heroes
            .iter()
            .enumerate()
            .map(|(i, h)| if h.ai { Some(AiBrain::new(i)) } else { None })
            .collect();
        let mut w = World {
            castle_hp: bal.castle.max_hp,
            cam: GameCamera::new(bal.world.width),
            waves: WaveDirector::new(tutorial),
            bal,
            clips,
            time: 0.0,
            players,
            brains,
            duck: false,
            magic_bursts: Vec::new(),
            enemies: Vec::with_capacity(64),
            next_id: 1,
            structures: Vec::with_capacity(32),
            projectiles: Vec::with_capacity(256),
            drifts: Vec::new(),
            ice: Vec::new(),
            rolls: Vec::new(),
            platforms: Vec::new(),
            obstacles: Vec::new(),
            hazards: Vec::new(),
            pickups: Vec::new(),
            footprints: Vec::with_capacity(64),
            toys: Vec::new(),
            castle_flash: 0.0,
            particles: Particles::new(particle_cap),
            sfx: Vec::new(),
            banners: Vec::new(),
            stats: Stats::default(),
            ult: Ultimate::default(),
            boss: None,
            storm: 0.35,
            storm_target: 0.35,
            wind: -40.0,
            outcome: None,
            outcome_t: 0.0,
            sunrise: 0.0,
            effects,
            frost_flash: 0.0,
            tutorial_active: tutorial,
            hint_cooldown: 0.0,
            shown_hints: Vec::new(),
            castle_alarm: 0.0,
            kz_egg: false,
            baursak_seen: false,
        };
        w.cam.effects = effects;
        w.build_arena();
        w
    }

    fn build_arena(&mut self) {
        let g = self.bal.world.ground_y;
        let max = self.bal.snow.drift_max;
        for (x, amt) in [
            (700.0, 1.0),
            (1080.0, 0.8),
            (1560.0, 1.0),
            (1980.0, 0.7),
            (2380.0, 0.9),
        ] {
            self.drifts.push(Drift::new(x, max * amt, max));
        }
        self.ice.push(IceZone::new(1200.0, 1440.0, false));
        self.ice.push(IceZone::new(2060.0, 2260.0, false));
        self.platforms
            .push(Platform::new(960.0, g - 165.0, 150.0, "platform_a"));
        self.platforms
            .push(Platform::new(1700.0, g - 190.0, 170.0, "platform_b"));
        self.platforms
            .push(Platform::new(2160.0, g - 300.0, 110.0, "platform_c"));
        for i in 0..5 {
            self.toys.push(ToySoldier {
                x: 160.0 + i as f32 * 70.0,
                thaw: 0.0,
                hop: i as f32 * 0.7,
            });
        }
        self.cam.center = vec2(self.players[0].body.pos.x, 360.0);
    }

    pub fn ground(&self) -> f32 {
        self.bal.world.ground_y
    }

    pub fn sound(&mut self, key: &'static str, vol: f32) {
        if self.sfx.len() < 32 {
            self.sfx.push((key, vol));
        }
    }

    pub fn banner(&mut self, key: &str, arg: &str, dur: f32, big: bool) {
        self.banners.retain(|b| b.big != big);
        self.banners.push(Banner {
            key: key.to_string(),
            arg: arg.to_string(),
            t: 0.0,
            dur,
            big,
        });
    }

    /// One-time contextual hint.
    pub fn hint(&mut self, key: &'static str) {
        if self.shown_hints.contains(&key) || self.hint_cooldown > 0.0 {
            return;
        }
        self.shown_hints.push(key);
        self.hint_cooldown = 6.0;
        self.banner(key, "", 5.0, false);
    }

    pub fn alloc_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    pub fn is_on_ice(&self, x: f32) -> bool {
        self.ice
            .iter()
            .any(|z| z.frozen() && x >= z.x0 && x <= z.x1)
    }

    pub fn is_boss_fight(&self) -> bool {
        self.boss.is_some()
    }

    /// Main fixed-step update. `cmds[i]` drives human hero `i`; computer
    /// partners decide for themselves.
    pub fn step(&mut self, cmds: &[PlayerCmd], dt: f32) {
        // hit-stop freezes the simulation briefly (but not timers of UI)
        if self.cam.hitstop > 0.0 {
            self.cam.hitstop -= dt;
            self.update_camera(dt);
            return;
        }
        self.time += dt;
        self.hint_cooldown = (self.hint_cooldown - dt).max(0.0);
        self.castle_flash = (self.castle_flash - dt * 3.0).max(0.0);
        self.frost_flash = (self.frost_flash - dt * 2.5).max(0.0);
        self.castle_alarm = (self.castle_alarm - dt).max(0.0);
        for b in self.banners.iter_mut() {
            b.t += dt;
        }
        self.banners.retain(|b| b.t < b.dur);

        // weather
        self.storm += (self.storm_target - self.storm) * (1.0 - (-dt * 0.6).exp());
        let target_wind = -30.0 - 160.0 * self.storm;
        self.wind += (target_wind - self.wind) * (1.0 - (-dt).exp());

        self.update_waves(dt);
        for pi in 0..self.players.len() {
            let cmd = if let Some(mut brain) = self.brains.get_mut(pi).and_then(|b| b.take()) {
                let c = brain.think(self, dt);
                self.brains[pi] = Some(brain);
                c
            } else {
                cmds.get(pi).copied().unwrap_or_default()
            };
            self.update_player(pi, &cmd, dt);
        }
        self.update_ultimate(dt);
        self.update_snow(dt);
        self.update_structures(dt);
        self.update_enemies(dt);
        self.update_boss(dt);
        self.update_projectiles(dt);
        self.update_hazards(dt);
        self.update_pickups(dt);
        self.particles.update(dt);
        for b in self.magic_bursts.iter_mut() {
            b.1 += dt;
        }
        self.magic_bursts.retain(|b| b.1 < 0.6);
        self.update_camera(dt);

        if self.outcome.is_some() {
            self.outcome_t += dt;
        } else if self.castle_hp <= 0.0 {
            self.outcome = Some(Outcome::DefeatCastle);
            self.castle_hp = 0.0;
            self.sound("laugh", 1.0);
            self.cam.add_trauma(0.8);
        } else if self.players.iter().all(|p| p.dead_done()) {
            self.outcome = Some(Outcome::DefeatHero);
        }
        if self.outcome == Some(Outcome::Victory) {
            self.sunrise = (self.sunrise + dt * 0.18).min(1.0);
            self.storm_target = 0.0;
            for t in self.toys.iter_mut() {
                t.thaw = (t.thaw + dt * 0.35).min(1.0);
                t.hop += dt;
            }
        }
    }

    /// Follow the heroes: one hero gets the classic look-ahead, two heroes
    /// are framed together and the view zooms out (up to a limit) to fit them.
    pub fn update_camera(&mut self, dt: f32) {
        let alive: Vec<&Player> = self.players.iter().filter(|p| p.alive()).collect();
        let group: Vec<&Player> = if alive.is_empty() {
            self.players.iter().collect()
        } else {
            alive
        };
        if group.len() == 1 {
            let p = group[0];
            self.cam.group_zoom = 1.0;
            self.cam.update(p.body.pos, p.facing, p.body.vel.x, dt);
        } else {
            let min_x = group.iter().map(|p| p.body.pos.x).fold(f32::MAX, f32::min);
            let max_x = group.iter().map(|p| p.body.pos.x).fold(f32::MIN, f32::max);
            let min_y = group.iter().map(|p| p.body.pos.y).fold(f32::MAX, f32::min);
            let span = max_x - min_x + 560.0;
            self.cam.group_zoom = (VIEW_W / span).clamp(MIN_GROUP_ZOOM, 1.0);
            let mid = vec2((min_x + max_x) * 0.5, min_y);
            let vx = group.iter().map(|p| p.body.vel.x).sum::<f32>() / group.len() as f32;
            self.cam.update(mid, 0.0, vx * 0.5, dt);
        }
    }

    /// Index of the live hero nearest to `x` (any hero if all are down).
    pub fn nearest_player(&self, x: f32) -> usize {
        let mut best = 0;
        let mut bd = f32::MAX;
        for (i, p) in self.players.iter().enumerate() {
            let d = (p.body.pos.x - x).abs() + if p.alive() { 0.0 } else { 1e6 };
            if d < bd {
                bd = d;
                best = i;
            }
        }
        best
    }

    /// The hero is currently performing the ultimate (untouchable, rooted).
    pub fn in_ult(&self, pi: usize) -> bool {
        self.ult.active && self.ult.owner == pi
    }

    /// World x of the «Қарағанды · 1934» signpost next to the castle.
    pub fn sign_x(&self) -> f32 {
        self.bal.world.castle_x + 150.0
    }

    /// Easter egg: press Collect at the signpost.
    pub fn try_karaganda_egg(&mut self, pi: usize) -> bool {
        if self.kz_egg || (self.players[pi].body.pos.x - self.sign_x()).abs() > 70.0 {
            return false;
        }
        self.kz_egg = true;
        self.players[pi].snow = self.bal.player.max_snow;
        self.banner("egg_karaganda", "", 3.0, false);
        self.sound("fanfare", 0.9);
        let p = vec2(self.sign_x(), self.ground() - 90.0);
        for _ in 0..12 {
            self.particles
                .sparkle(p, crate::rendering::palette::OLD_GOLD);
        }
        true
    }

    pub fn update_pickups(&mut self, dt: f32) {
        let g = self.ground();
        let heroes: Vec<(Vec2, bool)> = self
            .players
            .iter()
            .map(|p| (p.body.pos, p.alive()))
            .collect();
        let mut heal: Vec<(usize, i32)> = Vec::new();
        let mut baursak = false;
        for k in self.pickups.iter_mut() {
            k.t += dt;
            k.vel.y += 1400.0 * dt;
            k.pos += k.vel * dt;
            // hearts dropped by mice at the spawn edge must stay reachable
            let wmax = self.bal.world.width - 100.0;
            if k.pos.x > wmax || k.pos.x < 100.0 {
                k.pos.x = k.pos.x.clamp(100.0, wmax);
                k.vel.x = -k.vel.x * 0.4;
            }
            if k.pos.y > g - 20.0 {
                k.pos.y = g - 20.0;
                k.vel = vec2(k.vel.x * 0.5, -k.vel.y.abs() * 0.3);
            }
            if k.t <= 0.3 {
                continue;
            }
            let who = heroes
                .iter()
                .enumerate()
                .filter(|(_, (pos, alive))| *alive && k.pos.distance(*pos - vec2(0.0, 50.0)) < 70.0)
                .min_by(|a, b| {
                    let da = k.pos.distance(a.1 .0);
                    let db = k.pos.distance(b.1 .0);
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i);
            if let Some(i) = who {
                k.t = 999.0;
                heal.push((i, if k.kind == 1 { 2 } else { 1 }));
                baursak |= k.kind == 1;
            }
        }
        self.pickups.retain(|k| k.t < 14.0);
        if baursak && !self.baursak_seen {
            self.baursak_seen = true;
            self.banner("egg_baursak", "", 2.5, false);
        }
        for (i, n) in heal {
            let pp = self.players[i].body.pos;
            for _ in 0..n {
                let max_hp = self.bal.player.max_hp;
                let max_snow = self.bal.player.max_snow;
                let p = &mut self.players[i];
                if p.hp < max_hp {
                    p.hp += 1;
                } else {
                    p.snow = (p.snow + 10.0).min(max_snow);
                }
                self.sound("collect", 1.0);
                self.particles
                    .sparkle(pp - vec2(0.0, 80.0), crate::rendering::palette::OLD_GOLD);
            }
            self.magic_bursts.push((pp - vec2(0.0, 80.0), 0.0));
        }
    }
}
