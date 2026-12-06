//! Projectiles: snowballs (hero, towers, ultimate), musket balls, fire bombs,
//! cannonballs, boss fire / ice. Stored in a reused Vec (capacity reserved).

use crate::physics::Aabb;
use crate::world::World;
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Team {
    Ally,
    Enemy,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProjKind {
    Snowball,
    TowerBall,
    /// ultimate barrage ball, size factor
    UltBall(f32),
    Bullet,
    FireBomb,
    Cannonball,
    BossFire,
    BossIce,
}

#[derive(Clone, Copy, Debug)]
pub struct Projectile {
    pub pos: Vec2,
    pub vel: Vec2,
    pub kind: ProjKind,
    pub team: Team,
    pub damage: f32,
    pub life: f32,
    pub gravity: f32,
    pub radius: f32,
    pub rot: f32,
    pub alive: bool,
    pub target: Option<u32>,
    pub age: f32,
}

impl Projectile {
    pub fn new(pos: Vec2, vel: Vec2, kind: ProjKind, team: Team, damage: f32) -> Projectile {
        let (radius, gravity, life) = match kind {
            ProjKind::Snowball => (13.0, 260.0, 1.6),
            ProjKind::TowerBall => (12.0, 900.0, 2.0),
            ProjKind::UltBall(s) => (12.0 + 10.0 * s, 0.0, 2.2),
            ProjKind::Bullet => (8.0, 0.0, 2.0),
            ProjKind::FireBomb => (14.0, 900.0, 3.0),
            ProjKind::Cannonball => (16.0, 700.0, 4.0),
            ProjKind::BossFire => (20.0, 600.0, 4.0),
            ProjKind::BossIce => (14.0, 0.0, 3.0),
        };
        Projectile {
            pos,
            vel,
            kind,
            team,
            damage,
            life,
            gravity,
            radius,
            rot: 0.0,
            alive: true,
            target: None,
            age: 0.0,
        }
    }

    pub fn is_fire(&self) -> bool {
        matches!(self.kind, ProjKind::FireBomb | ProjKind::BossFire)
    }
}

/// Arc velocity hitting `to` from `from` after `time` seconds under gravity `g`.
pub fn ballistic(from: Vec2, to: Vec2, time: f32, g: f32) -> Vec2 {
    let d = to - from;
    vec2(d.x / time, (d.y - 0.5 * g * time * time) / time)
}

impl World {
    pub fn update_projectiles(&mut self, dt: f32) {
        let g = self.ground();
        let castle_x = self.bal.world.castle_x;
        let mut i = 0;
        while i < self.projectiles.len() {
            let mut p = self.projectiles[i];
            p.age += dt;
            p.life -= dt;
            // homing for ultimate balls
            if let (ProjKind::UltBall(_), Some(tid)) = (p.kind, p.target) {
                if let Some(e) = self.enemies.iter().find(|e| e.id == tid && e.alive) {
                    let want = (e.center() - p.pos).normalize_or_zero() * p.vel.length();
                    p.vel = p.vel.lerp(want, (dt * 5.0).min(1.0));
                }
            }
            // the boss vortex drags everything
            for h in &self.hazards {
                if h.kind == crate::world::HazardKind::Vortex && h.t > h.warn {
                    let d = h.pos - p.pos;
                    if d.length() < 220.0 {
                        p.vel += d.normalize_or_zero() * 900.0 * dt;
                    }
                }
            }
            p.vel.y += p.gravity * dt;
            p.pos += p.vel * dt;
            p.rot += p.vel.x.signum() * 10.0 * dt;
            if p.is_fire() && rand::gen_range(0.0, 1.0) < 0.5 {
                self.particles.flame(p.pos);
            }
            self.projectiles[i] = p;
            if p.life <= 0.0 || p.pos.x < -50.0 || p.pos.x > self.bal.world.width + 80.0 {
                self.projectiles[i].alive = false;
            } else if p.pos.y >= g - 2.0 {
                self.projectile_ground(i);
            } else {
                match p.team {
                    Team::Ally => self.ally_projectile_hits(i),
                    Team::Enemy => self.enemy_projectile_hits(i, castle_x),
                }
            }
            i += 1;
        }
        self.projectiles.retain(|p| p.alive);
    }

    fn projectile_ground(&mut self, i: usize) {
        let p = self.projectiles[i];
        self.projectiles[i].alive = false;
        let g = self.ground();
        let at = vec2(p.pos.x, g - 4.0);
        match p.kind {
            ProjKind::FireBomb | ProjKind::BossFire => {
                self.melt_ground(p.pos.x, 0.8);
                for _ in 0..6 {
                    self.particles.flame(at);
                }
                self.particles.puff(at - vec2(0.0, 20.0), 0.7, true);
                // splash damage to forts and the hero
                let near: Vec<usize> = self
                    .structures
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.alive && (s.pos_x() - p.pos.x).abs() < 80.0)
                    .map(|(i, _)| i)
                    .collect();
                for s in near {
                    self.damage_structure(s, p.damage * 0.6, true);
                }
                for pi in 0..self.players.len() {
                    let q = &self.players[pi].body;
                    if (q.pos.x - p.pos.x).abs() < 60.0 && q.on_ground {
                        self.hurt_player(pi, 1, p.pos.x, false);
                    }
                }
                self.sound("fire", 0.6);
            }
            ProjKind::Cannonball => {
                self.particles.snow_burst(at, 18, 500.0, g);
                self.particles.puff(at - vec2(0.0, 30.0), 1.0, true);
                self.cam.add_trauma(0.18);
                if p.pos.x < self.bal.world.castle_x + 40.0 {
                    self.damage_castle(p.damage);
                }
                for pi in 0..self.players.len() {
                    let q = &self.players[pi].body;
                    if (q.pos.x - p.pos.x).abs() < 80.0 && q.on_ground {
                        self.hurt_player(pi, 1, p.pos.x, false);
                    }
                }
                self.sound("cannon", 0.6);
            }
            ProjKind::Snowball | ProjKind::TowerBall | ProjKind::UltBall(_) => {
                self.particles.snow_burst(at, 5, 200.0, g);
                // missed snowballs feed the nearest drift a little
                if let Some(d) = self
                    .drifts
                    .iter_mut()
                    .find(|d| (d.x - p.pos.x).abs() < d.radius())
                {
                    d.amount = (d.amount + 0.4).min(d.max);
                }
            }
            ProjKind::BossIce => {
                self.particles.shards(at, 5);
            }
            ProjKind::Bullet => {
                self.particles.puff(at, 0.3, true);
            }
        }
    }

    fn ally_projectile_hits(&mut self, i: usize) {
        let p = self.projectiles[i];
        // enemy bullets can be shot down
        for j in 0..self.projectiles.len() {
            let q = self.projectiles[j];
            if q.alive
                && q.team == Team::Enemy
                && q.kind == ProjKind::Bullet
                && q.pos.distance(p.pos) < p.radius + q.radius
            {
                self.projectiles[j].alive = false;
                self.projectiles[i].alive = false;
                self.particles.snow_burst(p.pos, 6, 200.0, self.ground());
                return;
            }
        }
        for k in 0..self.obstacles.len() {
            let o = self.obstacles[k];
            if o.alive
                && Aabb::from_feet(vec2(o.x, self.ground()), 90.0, 85.0).circle_hit(p.pos, p.radius)
            {
                self.projectiles[i].alive = false;
                self.obstacles[k].shake = 1.0;
                self.particles.snow_burst(p.pos, 6, 200.0, self.ground());
                return;
            }
        }
        let mut hit: Option<usize> = None;
        for (j, e) in self.enemies.iter().enumerate() {
            if e.alive && e.dying <= 0.0 && e.hurtbox().circle_hit(p.pos, p.radius) {
                hit = Some(j);
                break;
            }
        }
        if let Some(j) = hit {
            self.projectiles[i].alive = false;
            let (freeze, kb) = match p.kind {
                ProjKind::UltBall(s) => (0.0, 120.0 + 80.0 * s),
                ProjKind::TowerBall => (0.0, 90.0),
                _ => (0.0, 140.0),
            };
            let _ = freeze;
            self.damage_enemy(
                j,
                p.damage,
                p.vel.x.signum(),
                kb,
                matches!(p.kind, ProjKind::UltBall(_)),
            );
            if let ProjKind::UltBall(_) = p.kind {
                // ice creeps over the mouse with every barrage hit
                let ft = self.bal.ultimate.freeze_time;
                let mut freeze_now = false;
                if let Some(e) = self.enemies.get_mut(j) {
                    e.chill += 0.36;
                    if e.chill >= 1.0 {
                        e.chill = 0.0;
                        freeze_now = true;
                    }
                }
                if freeze_now {
                    self.freeze_enemy(j, ft);
                    self.sound("freeze", 0.6);
                }
            }
            self.particles.snow_burst(p.pos, 8, 260.0, self.ground());
            if let ProjKind::UltBall(s) = p.kind {
                self.particles.spawn(crate::particles::Particle {
                    pos: p.pos,
                    life: 0.3,
                    max_life: 0.3,
                    sprite: "u_impact",
                    size: 0.5 + 0.3 * s,
                    front: true,
                    ..Default::default()
                });
            } else {
                self.particles.spawn(crate::particles::Particle {
                    pos: p.pos,
                    life: 0.16,
                    max_life: 0.16,
                    sprite: "hit_a",
                    size: 0.45,
                    rot: rand::gen_range(0.0, 6.0),
                    front: true,
                    ..Default::default()
                });
            }
            return;
        }
        let boss_hit = self
            .boss
            .as_ref()
            .map(|b| b.hit_test(p.pos, p.radius))
            .unwrap_or(false);
        if boss_hit {
            self.projectiles[i].alive = false;
            let dmg = match p.kind {
                ProjKind::UltBall(_) => p.damage * self.bal.ultimate.boss_damage_scale,
                _ => p.damage,
            };
            self.damage_boss(dmg, p.pos);
            self.particles.snow_burst(p.pos, 8, 260.0, self.ground());
            self.particles.spawn(crate::particles::Particle {
                pos: p.pos,
                life: 0.16,
                max_life: 0.16,
                sprite: "hit_b",
                size: 0.4,
                rot: rand::gen_range(0.0, 6.0),
                front: true,
                ..Default::default()
            });
        }
    }

    fn enemy_projectile_hits(&mut self, i: usize, castle_x: f32) {
        let p = self.projectiles[i];
        let g = self.ground();
        // forts
        let mut hit_s: Option<usize> = None;
        for (j, s) in self.structures.iter().enumerate() {
            if s.blocks() && s.aabb(g).circle_hit(p.pos, p.radius) {
                hit_s = Some(j);
                break;
            }
        }
        if let Some(j) = hit_s {
            self.projectiles[i].alive = false;
            self.damage_structure(j, p.damage, p.is_fire());
            if p.is_fire() {
                for _ in 0..4 {
                    self.particles.flame(p.pos);
                }
            } else {
                self.particles.snow_burst(p.pos, 6, 200.0, g);
            }
            return;
        }
        // heroes (an invulnerable hero lets the shot fly through)
        let mut touched = false;
        for pi in 0..self.players.len() {
            let pl = &self.players[pi];
            if !pl.alive() || !pl.hurtbox().circle_hit(p.pos, p.radius) {
                continue;
            }
            touched = true;
            if pl.invuln <= 0.0 && !self.in_ult(pi) {
                self.projectiles[i].alive = false;
                let stun = p.kind == ProjKind::BossIce;
                self.hurt_player(
                    pi,
                    1,
                    p.pos.x - p.vel.x.signum() * 10.0,
                    stun && rand::gen_range(0, 3) == 0,
                );
                if p.is_fire() {
                    for _ in 0..4 {
                        self.particles.flame(p.pos);
                    }
                }
                return;
            }
        }
        if touched {
            return;
        }
        // castle
        if p.pos.x < castle_x - 20.0 && p.pos.y > g - 330.0 {
            self.projectiles[i].alive = false;
            self.damage_castle(p.damage);
            self.particles.puff(p.pos, 0.7, true);
        }
    }

    pub fn damage_castle(&mut self, dmg: f32) {
        if self.outcome.is_some() {
            return;
        }
        self.castle_hp = (self.castle_hp - dmg).max(0.0);
        self.castle_flash = 1.0;
        if self.castle_alarm <= 0.0 {
            self.castle_alarm = 8.0;
            self.banner("castle_attack", "", 2.0, false);
        }
        self.cam.add_trauma(0.08);
    }
}
