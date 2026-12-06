//! Snow forts: walls block the march, towers shoot, snowmen brawl.
//! They crack in stages, melt under fire (shrinking, dripping, steaming) and
//! crumble back into a snowdrift when destroyed.

use crate::physics::Aabb;
use crate::projectiles::{ProjKind, Projectile, Team};
use crate::world::{BuildKind, World};
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Structure {
    pub kind: BuildKind,
    pub x: f32,
    pub hp: f32,
    pub max_hp: f32,
    /// 0 fresh … 1 mostly melted (visual shrink)
    pub melt: f32,
    pub build_t: f32,
    pub cooldown: f32,
    pub flash: f32,
    pub shake: f32,
    pub alive: bool,
    /// snowman brawler offset from home
    pub hop_x: f32,
    pub hop_y: f32,
    pub hop_vy: f32,
    pub punch_t: f32,
    pub facing: f32,
    pub drip: f32,
}

impl Structure {
    pub fn width(&self) -> f32 {
        match self.kind {
            BuildKind::Wall => 120.0,
            BuildKind::Tower => 100.0,
            BuildKind::Snowman => 80.0,
        }
    }
    pub fn height(&self) -> f32 {
        let h = match self.kind {
            BuildKind::Wall => 115.0,
            BuildKind::Tower => 170.0,
            BuildKind::Snowman => 105.0,
        };
        h * (1.0 - self.melt * 0.45)
    }
    pub fn pos_x(&self) -> f32 {
        self.x + self.hop_x
    }
    pub fn aabb(&self, ground: f32) -> Aabb {
        Aabb::from_feet(
            vec2(self.pos_x(), ground + self.hop_y),
            self.width(),
            self.height(),
        )
    }
    pub fn blocks(&self) -> bool {
        self.alive && self.build_t > 0.25
    }
    pub fn frame(&self) -> &'static str {
        let f = self.hp / self.max_hp;
        match self.kind {
            BuildKind::Wall => {
                if f > 0.6 {
                    "wall_full"
                } else if f > 0.28 {
                    "wall_cracked"
                } else {
                    "wall_destroyed"
                }
            }
            BuildKind::Tower => {
                if f > 0.6 {
                    "tower_full"
                } else if f > 0.28 {
                    "tower_cracked"
                } else {
                    "tower_destroyed"
                }
            }
            BuildKind::Snowman => {
                if f > 0.3 {
                    "snowman"
                } else {
                    "snowman_destroyed"
                }
            }
        }
    }
}

impl World {
    pub fn build_cost(&self, k: BuildKind) -> f32 {
        match k {
            BuildKind::Wall => self.bal.build.wall.cost,
            BuildKind::Tower => self.bal.build.tower.cost,
            BuildKind::Snowman => self.bal.build.snowman.cost,
        }
    }

    pub fn build_target_x(&self, pi: usize) -> f32 {
        let p = &self.players[pi];
        let x = p.body.pos.x + p.facing * 115.0;
        (x / 10.0).round() * 10.0
    }

    pub fn can_build_at(&self, pi: usize, kind: BuildKind, x: f32) -> bool {
        let w = &self.bal.world;
        if x < w.build_min_x || x > w.build_max_x {
            return false;
        }
        let me = &self.players[pi].body;
        if !me.on_ground || me.platform.is_some() {
            return false;
        }
        let half = match kind {
            BuildKind::Wall => 60.0,
            BuildKind::Tower => 50.0,
            BuildKind::Snowman => 40.0,
        };
        for s in &self.structures {
            if s.alive && (s.x - x).abs() < half + s.width() * 0.5 - 6.0 {
                return false;
            }
        }
        // do not seal a hero inside a wall
        if kind == BuildKind::Wall
            && self
                .players
                .iter()
                .any(|p| p.alive() && (p.body.pos.x - x).abs() < 70.0)
        {
            return false;
        }
        true
    }

    pub fn place_structure(&mut self, pi: usize, kind: BuildKind, x: f32) {
        if !self.can_build_at(pi, kind, x)
            && self
                .structures
                .iter()
                .any(|s| s.alive && (s.x - x).abs() < 30.0)
        {
            // something moved into the spot during the animation: refund
            self.players[pi].snow += self.build_cost(kind);
            return;
        }
        let hp = match kind {
            BuildKind::Wall => self.bal.build.wall.hp,
            BuildKind::Tower => self.bal.build.tower.hp,
            BuildKind::Snowman => self.bal.build.snowman.hp,
        };
        self.structures.push(Structure {
            kind,
            x,
            hp,
            max_hp: hp,
            melt: 0.0,
            build_t: 0.0,
            cooldown: 0.6,
            flash: 1.0,
            shake: 0.0,
            alive: true,
            hop_x: 0.0,
            hop_y: 0.0,
            hop_vy: 0.0,
            punch_t: 0.0,
            facing: 1.0,
            drip: 0.0,
        });
        self.stats.built += 1;
        let g = self.ground();
        self.particles.snow_burst(vec2(x, g - 20.0), 16, 380.0, g);
        self.particles.puff(vec2(x, g - 40.0), 0.9, true);
        self.cam.add_trauma(0.12);
        self.sound("build", 0.9);
    }

    /// Damage a fort; `fire` melts it (shrinks + puddle + steam).
    pub fn damage_structure(&mut self, i: usize, dmg: f32, fire: bool) {
        let g = self.ground();
        let mult = if fire {
            self.bal.snow.melt_multiplier
        } else {
            1.0
        };
        let Some(s) = self.structures.get_mut(i) else {
            return;
        };
        if !s.alive {
            return;
        }
        s.hp -= dmg * mult;
        s.flash = 1.0;
        s.shake = 1.0;
        let x = s.pos_x();
        let top = g - s.height();
        if fire {
            s.melt = (s.melt + dmg * mult / s.max_hp * 0.9).min(1.0);
            s.drip = 1.0;
        }
        let dead = s.hp <= 0.0;
        if fire {
            for _ in 0..3 {
                self.particles.steam(vec2(x, top + 30.0));
            }
            self.sound("melt", 0.7);
        } else {
            self.particles.snow_burst(vec2(x, top + 20.0), 5, 220.0, g);
            self.sound("crunch", 0.5);
        }
        if dead {
            self.destroy_structure(i, fire);
        }
    }

    fn destroy_structure(&mut self, i: usize, melted: bool) {
        let g = self.ground();
        let s = self.structures[i];
        self.structures[i].alive = false;
        let x = s.pos_x();
        self.particles.snow_burst(vec2(x, g - 40.0), 24, 520.0, g);
        self.particles.puff(vec2(x, g - 50.0), 1.2, true);
        self.particles.puff(vec2(x + 30.0, g - 30.0), 0.9, true);
        self.cam.add_trauma(0.2);
        self.sound("break", 1.0);
        // crumble into snow the hero can gather again
        let refund = self.build_cost(s.kind) * 0.35;
        if let Some(d) = self.drifts.iter_mut().find(|d| (d.x - x).abs() < 150.0) {
            d.amount = (d.amount + refund).min(d.max);
        } else {
            let max = self.bal.snow.drift_max * 0.6;
            self.drifts
                .push(crate::snow::Drift::new(x, refund.min(max), max));
        }
        if melted || s.melt > 0.3 {
            self.add_puddle(x, s.width() + 40.0);
        }
    }

    pub fn repair_structures(&mut self, frac: f32) {
        for s in self.structures.iter_mut().filter(|s| s.alive) {
            s.hp = (s.hp + s.max_hp * frac).min(s.max_hp);
            s.melt = (s.melt - frac * 2.0).max(0.0);
            s.flash = 1.0;
        }
    }

    pub fn update_structures(&mut self, dt: f32) {
        let g = self.ground();
        let tower = self.bal.build.tower.clone();
        let sm = self.bal.build.snowman.clone();
        let mut shots: Vec<Projectile> = Vec::new();
        let mut punches: Vec<(f32, f32)> = Vec::new();
        let mut drips: Vec<Vec2> = Vec::new();
        let enemy_pos: Vec<(usize, Vec2, bool)> = self
            .enemies
            .iter()
            .enumerate()
            .map(|(i, e)| (i, e.pos, e.alive && e.dying <= 0.0))
            .collect();
        let boss_target = self
            .boss
            .as_ref()
            .filter(|b| b.targetable())
            .map(|b| b.center());
        let mut sfx: Vec<&'static str> = Vec::new();
        for s in self.structures.iter_mut() {
            if !s.alive {
                continue;
            }
            s.build_t += dt;
            s.flash = (s.flash - dt * 4.0).max(0.0);
            s.shake = (s.shake - dt * 5.0).max(0.0);
            s.cooldown -= dt;
            s.punch_t = (s.punch_t - dt).max(0.0);
            if s.drip > 0.0 {
                s.drip -= dt * 0.3;
                if rand::gen_range(0.0, 1.0) < dt * 8.0 {
                    drips.push(vec2(
                        s.pos_x() + rand::gen_range(-s.width() * 0.4, s.width() * 0.4),
                        g - s.height() * 0.8,
                    ));
                }
            }
            match s.kind {
                BuildKind::Tower => {
                    if s.cooldown <= 0.0 {
                        let from = vec2(s.x + 10.0, g - s.height() - 10.0);
                        let mut best: Option<Vec2> = None;
                        let mut bd = tower.range;
                        for (_, p, ok) in &enemy_pos {
                            if !ok {
                                continue;
                            }
                            let d = (p.x - s.x).abs();
                            if d < bd && p.x > s.x - 120.0 {
                                bd = d;
                                best = Some(*p - vec2(0.0, 40.0));
                            }
                        }
                        if best.is_none() {
                            if let Some(bp) = boss_target {
                                if (bp.x - s.x).abs() < tower.range {
                                    best = Some(bp);
                                }
                            }
                        }
                        if let Some(t) = best {
                            s.cooldown = 1.0 / tower.rate;
                            // ballistic arc
                            let dx = t.x - from.x;
                            let time = (dx.abs() / 700.0).clamp(0.35, 0.9);
                            let vy = (t.y - from.y - 0.5 * 900.0 * time * time) / time;
                            let mut p = Projectile::new(
                                from,
                                vec2(dx / time, vy),
                                ProjKind::TowerBall,
                                Team::Ally,
                                tower.damage,
                            );
                            p.gravity = 900.0;
                            shots.push(p);
                            s.flash = 0.3;
                            sfx.push("shoot");
                        } else {
                            s.cooldown = 0.2;
                        }
                    }
                }
                BuildKind::Snowman => {
                    // hop toward the nearest enemy within range, never too far from home
                    let home = s.x;
                    let mut target: Option<f32> = None;
                    let mut bd = sm.range;
                    for (_, p, ok) in &enemy_pos {
                        if *ok && (p.x - home).abs() < bd {
                            bd = (p.x - home).abs();
                            target = Some(p.x);
                        }
                    }
                    let goal = target
                        .map(|t| (t - home).clamp(-140.0, 140.0) - (t - home).signum() * 50.0)
                        .unwrap_or(0.0);
                    if s.hop_y >= 0.0 && (goal - s.hop_x).abs() > 10.0 && s.cooldown <= 0.0 {
                        s.hop_vy = -380.0;
                        s.hop_y = -0.1;
                        s.cooldown = 0.25;
                        s.facing = (goal - s.hop_x).signum();
                    }
                    if s.hop_y < 0.0 {
                        s.hop_vy += 1600.0 * dt;
                        s.hop_y += s.hop_vy * dt;
                        s.hop_x += (goal - s.hop_x).signum() * 160.0 * dt;
                        if s.hop_y >= 0.0 {
                            s.hop_y = 0.0;
                            s.shake = 0.6;
                        }
                    }
                    if let Some(t) = target {
                        s.facing = (t - s.pos_x()).signum();
                        if (t - s.pos_x()).abs() < 95.0 && s.cooldown <= 0.0 && s.hop_y >= 0.0 {
                            s.cooldown = 1.0 / sm.rate;
                            s.punch_t = 0.25;
                            punches.push((s.pos_x() + s.facing * 55.0, sm.damage));
                            sfx.push("crunch");
                        }
                    }
                }
                BuildKind::Wall => {}
            }
        }
        for p in shots {
            self.projectiles.push(p);
        }
        for d in drips {
            self.particles.drop(d, g);
        }
        for k in sfx {
            self.sound(k, 0.45);
        }
        for (x, dmg) in punches {
            self.particles.snow_burst(vec2(x, g - 50.0), 8, 300.0, g);
            let hit: Vec<usize> = self
                .enemies
                .iter()
                .enumerate()
                .filter(|(_, e)| e.alive && e.dying <= 0.0 && (e.pos.x - x).abs() < 70.0)
                .map(|(i, _)| i)
                .collect();
            for i in hit {
                self.damage_enemy(i, dmg, 1.0, 260.0, false);
            }
        }
        self.structures.retain(|s| s.alive);
    }
}
