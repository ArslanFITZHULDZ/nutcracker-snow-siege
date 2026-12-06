//! The mouse army. Each mouse marches on the castle, stops to hack at forts,
//! and fights the hero. Hybrid animation: drawn poses + procedural gait,
//! anticipation lean, hit squash, freezing and a cartoon death pop.

use crate::animation::{Animator, Squash};
use crate::config::EnemyCfg;
use crate::physics::Aabb;
use crate::projectiles::{ballistic, ProjKind, Projectile, Team};
use crate::world::{Pickup, World};
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyKind {
    Runner,
    Swordsman,
    Firebug,
    Musketeer,
    Cannoneer,
    Heavy,
}

impl EnemyKind {
    pub fn name(self) -> &'static str {
        match self {
            EnemyKind::Runner => "runner",
            EnemyKind::Swordsman => "swordsman",
            EnemyKind::Firebug => "firebug",
            EnemyKind::Musketeer => "musketeer",
            EnemyKind::Cannoneer => "cannoneer",
            EnemyKind::Heavy => "heavy",
        }
    }
    pub fn ranged(self) -> bool {
        matches!(
            self,
            EnemyKind::Firebug | EnemyKind::Musketeer | EnemyKind::Cannoneer
        )
    }
    pub fn windup(self) -> f32 {
        match self {
            EnemyKind::Runner => 0.28,
            EnemyKind::Swordsman => 0.45,
            EnemyKind::Firebug => 0.55,
            EnemyKind::Musketeer => 0.5,
            EnemyKind::Cannoneer => 0.95,
            EnemyKind::Heavy => 0.7,
        }
    }
    pub fn size(self) -> Vec2 {
        match self {
            EnemyKind::Heavy => vec2(90.0, 120.0),
            EnemyKind::Cannoneer => vec2(110.0, 85.0),
            _ => vec2(56.0, 80.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EState {
    Walk,
    Windup,
    Attack,
    Hurt,
    Slip,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    None,
    /// a hero (index into `World::players`)
    Hero(usize),
    Fort(usize),
    Castle,
    Ice(f32),
}

#[derive(Clone, Debug)]
pub struct Enemy {
    pub id: u32,
    pub kind: EnemyKind,
    pub cfg: EnemyCfg,
    pub pos: Vec2,
    pub hp: f32,
    pub max_hp: f32,
    pub alive: bool,
    pub dying: f32,
    pub death_vel: Vec2,
    pub death_rot: f32,
    pub state: EState,
    pub state_t: f32,
    pub attack_cd: f32,
    pub frozen: f32,
    pub flash: f32,
    pub squash: Squash,
    pub anim: Animator,
    pub knock: f32,
    pub phase: f32,
    pub target: Target,
    pub training: bool,
    pub on_ice: bool,
    pub summoned: bool,
    pub was_on_ice: bool,
    pub chill: f32,
}

impl Enemy {
    pub fn center(&self) -> Vec2 {
        self.pos - vec2(0.0, self.kind.size().y * 0.5)
    }
    pub fn hurtbox(&self) -> Aabb {
        let s = self.kind.size();
        Aabb::from_feet(self.pos, s.x, s.y)
    }
    pub fn active(&self) -> bool {
        self.alive && self.dying <= 0.0
    }
}

impl World {
    pub fn spawn_enemy(&mut self, kind: EnemyKind, x: f32) -> u32 {
        let cfg = self.bal.enemy(kind.name()).clone();
        let id = self.alloc_id();
        let clips = self.clips.clone();
        let mut anim = Animator::new("runner_walk");
        anim.force(&clips, &format!("{}_walk", kind.name()));
        let hp_scale = if self.boss.is_some() { 1.15 } else { 1.0 };
        self.enemies.push(Enemy {
            id,
            kind,
            hp: cfg.hp * hp_scale,
            max_hp: cfg.hp * hp_scale,
            cfg,
            pos: vec2(x, self.ground()),
            alive: true,
            dying: 0.0,
            death_vel: Vec2::ZERO,
            death_rot: 0.0,
            state: EState::Walk,
            state_t: 0.0,
            attack_cd: 0.5,
            frozen: 0.0,
            flash: 0.0,
            squash: Squash::default(),
            anim,
            knock: 0.0,
            phase: rand::gen_range(0.0, 6.0),
            target: Target::None,
            training: false,
            on_ice: false,
            summoned: false,
            was_on_ice: false,
            chill: 0.0,
        });
        id
    }

    pub fn active_enemies(&self) -> usize {
        self.enemies.iter().filter(|e| e.active()).count()
    }

    fn pick_target(&self, e: &Enemy) -> Target {
        let g = self.ground();
        let range = e.cfg.range;
        let x = e.pos.x;
        // march fully into the arena before engaging: a musketeer stopping
        // off-screen to shoot could never be hit back and would stall the wave
        if x > self.bal.world.width - 90.0 {
            return Target::None;
        }
        // forts directly ahead block the march
        let mut fort: Option<(usize, f32)> = None;
        for (i, s) in self.structures.iter().enumerate() {
            if !s.blocks() {
                continue;
            }
            let front = s.pos_x() + s.width() * 0.5;
            let d = x - front;
            let reach = if e.kind.ranged() {
                range
            } else {
                range * 0.5 + 6.0
            };
            if d > -s.width() * 0.6 && d < reach && fort.map(|f| d < f.1).unwrap_or(true) {
                fort = Some((i, d));
            }
        }
        // the closest hero this mouse can actually reach
        let mut hero: Option<(usize, f32)> = None;
        for (pi, p) in self.players.iter().enumerate() {
            let hero_dx = x - p.body.pos.x;
            let hero_hit = p.alive()
                && !self.in_ult(pi)
                && p.body.pos.y > g - 140.0
                && match e.kind {
                    EnemyKind::Musketeer => hero_dx > 0.0 && hero_dx < range,
                    EnemyKind::Firebug => hero_dx > 60.0 && hero_dx < range,
                    EnemyKind::Cannoneer => false,
                    _ => hero_dx.abs() < range * 0.75 + 24.0,
                };
            if hero_hit && hero.map(|h| hero_dx.abs() < h.1.abs()).unwrap_or(true) {
                hero = Some((pi, hero_dx));
            }
        }
        if let Some((i, _)) = fort {
            if !hero.map(|h| h.1.abs() < 60.0).unwrap_or(false) {
                return Target::Fort(i);
            }
        }
        if let Some((pi, _)) = hero {
            return Target::Hero(pi);
        }
        if e.kind == EnemyKind::Firebug {
            for z in &self.ice {
                let mid = (z.x0 + z.x1) * 0.5;
                if z.frozen() && x - mid > 80.0 && x - mid < range {
                    return Target::Ice(mid);
                }
            }
        }
        let castle_front = self.bal.world.castle_x;
        let reach = if e.kind.ranged() {
            range
        } else {
            e.cfg.range * 0.5
        };
        if x - castle_front < reach {
            return Target::Castle;
        }
        Target::None
    }

    pub fn update_enemies(&mut self, dt: f32) {
        let g = self.ground();
        let clips = self.clips.clone();
        let n = self.enemies.len();
        for i in 0..n {
            let mut e = self.enemies[i].clone();
            if !e.alive {
                continue;
            }
            e.flash = (e.flash - dt * 5.0).max(0.0);
            e.chill = (e.chill - dt * 0.15).max(0.0);
            e.squash.update(dt);
            if e.dying > 0.0 {
                e.dying += dt;
                e.death_vel.y += 1600.0 * dt;
                e.pos += e.death_vel * dt;
                e.death_rot += dt * 9.0 * e.death_vel.x.signum();
                if e.dying > 1.1 {
                    e.alive = false;
                }
                self.enemies[i] = e;
                continue;
            }
            // knockback
            if e.knock.abs() > 1.0 {
                e.pos.x += e.knock * dt;
                e.knock *= (1.0 - dt * 7.0).max(0.0);
            }
            if e.frozen > 0.0 {
                e.frozen -= dt;
                if e.frozen <= 0.0 {
                    self.particles.shards(e.center(), 6);
                    self.sound("freeze", 0.4);
                }
                e.pos.x = e.pos.x.min(self.bal.world.width + 60.0);
                self.enemies[i] = e;
                continue;
            }
            e.state_t += dt;
            e.attack_cd -= dt;
            let ice_here = self.is_on_ice(e.pos.x);
            e.on_ice = ice_here;
            // slipping on ice: mice are not built for it
            if ice_here
                && !e.was_on_ice
                && e.state == EState::Walk
                && e.kind != EnemyKind::Heavy
                && rand::gen_range(0, 100) < 45
            {
                e.state = EState::Slip;
                e.state_t = 0.0;
                e.squash.kick(-0.3);
                self.sound("squeak", 0.5);
            }
            e.was_on_ice = ice_here;
            let speed = e.cfg.speed * if e.training { 0.45 } else { 1.0 };
            match e.state {
                EState::Slip => {
                    e.pos.x -= speed * 1.6 * dt;
                    if e.state_t > 1.0 {
                        e.state = EState::Walk;
                    }
                }
                EState::Hurt => {
                    if e.state_t > 0.18 {
                        e.state = EState::Walk;
                    }
                }
                EState::Walk => {
                    let t = if e.training {
                        Target::None
                    } else {
                        self.pick_target(&e)
                    };
                    e.target = t;
                    if t != Target::None {
                        if e.attack_cd <= 0.0 {
                            e.state = EState::Windup;
                            e.state_t = 0.0;
                            e.squash.kick(0.18);
                        }
                    } else {
                        e.pos.x -= speed * if ice_here { 1.35 } else { 1.0 } * dt;
                        e.phase += dt * speed * 0.09;
                    }
                    e.anim.play(&clips, &format!("{}_walk", e.kind.name()));
                }
                EState::Windup => {
                    if e.state_t > e.kind.windup() {
                        e.state = EState::Attack;
                        e.state_t = 0.0;
                        e.anim
                            .play_ex(&clips, &format!("{}_attack", e.kind.name()), true);
                        // Damage is dealt on this tick; display the hit pose now.
                        e.anim.frame = 1;
                        e.anim.time = 1.0 / 6.0;
                        e.squash.kick(-0.25);
                        self.enemy_attack(&mut e, g);
                        e.attack_cd = e.cfg.attack_rate * rand::gen_range(0.85, 1.15);
                    }
                }
                EState::Attack => {
                    if e.state_t > 0.3 {
                        e.state = EState::Walk;
                    }
                }
            }
            e.anim.update(&clips, dt);
            // never walk past the castle gate
            e.pos.x = e.pos.x.max(self.bal.world.castle_x - 10.0);
            self.enemies[i] = e;
        }
        self.enemies.retain(|e| e.alive);
    }

    fn enemy_attack(&mut self, e: &mut Enemy, g: f32) {
        let dmg = e.cfg.damage;
        let target = self.pick_target(e);
        let hand = vec2(e.pos.x - 40.0 * e.cfg.scale, e.pos.y - 55.0 * e.cfg.scale);
        match e.kind {
            EnemyKind::Runner | EnemyKind::Swordsman | EnemyKind::Heavy => match target {
                Target::Fort(i) => {
                    let mult = if e.kind == EnemyKind::Heavy { 2.2 } else { 1.0 };
                    self.damage_structure(i, dmg * mult, false);
                    self.sound("slash", 0.4);
                }
                Target::Hero(pi) => {
                    let pp = self.players[pi].body.pos;
                    if (pp.x - e.pos.x).abs() < e.cfg.range + 40.0 && pp.y > g - 150.0 {
                        let hearts = if e.kind == EnemyKind::Heavy { 2 } else { 1 };
                        self.hurt_player(pi, hearts, e.pos.x, e.kind == EnemyKind::Heavy);
                    }
                    self.sound("slash", 0.4);
                }
                Target::Castle => {
                    self.damage_castle(dmg * 0.5);
                    self.sound("crunch", 0.3);
                }
                _ => {}
            },
            EnemyKind::Firebug => {
                let to = match target {
                    Target::Fort(i) => vec2(self.structures[i].pos_x(), g - 40.0),
                    Target::Hero(pi) => self.players[pi].body.pos - vec2(0.0, 40.0),
                    Target::Castle => vec2(self.bal.world.castle_x - 60.0, g - 160.0),
                    Target::Ice(x) => vec2(x + rand::gen_range(-40.0, 40.0), g),
                    Target::None => return,
                };
                let t = ((hand.x - to.x).abs() / 420.0).clamp(0.5, 1.1);
                self.projectiles.push(Projectile::new(
                    hand,
                    ballistic(hand, to, t, 900.0),
                    ProjKind::FireBomb,
                    Team::Enemy,
                    dmg,
                ));
                self.sound("fire", 0.5);
            }
            EnemyKind::Musketeer => {
                let to = match target {
                    Target::Fort(i) => vec2(self.structures[i].pos_x(), g - 50.0),
                    Target::Hero(pi) => self.players[pi].body.pos - vec2(0.0, 70.0),
                    Target::Castle => vec2(self.bal.world.castle_x - 80.0, g - 120.0),
                    _ => return,
                };
                let dir = (to - hand).normalize_or_zero();
                self.projectiles.push(Projectile::new(
                    hand,
                    dir * 620.0,
                    ProjKind::Bullet,
                    Team::Enemy,
                    dmg,
                ));
                self.particles.puff(hand, 0.35, true);
                self.sound("shoot", 0.4);
            }
            EnemyKind::Cannoneer => {
                let muzzle = vec2(e.pos.x - 70.0, e.pos.y - 60.0);
                let to = match target {
                    Target::Fort(i) => vec2(self.structures[i].pos_x(), g - 60.0),
                    Target::Castle => vec2(self.bal.world.castle_x - 120.0, g - 100.0),
                    _ => return,
                };
                let t = ((muzzle.x - to.x).abs() / 520.0).clamp(0.7, 1.6);
                let mut b = Projectile::new(
                    muzzle,
                    ballistic(muzzle, to, t, 700.0),
                    ProjKind::Cannonball,
                    Team::Enemy,
                    dmg,
                );
                b.gravity = 700.0;
                self.projectiles.push(b);
                self.particles.puff(muzzle, 0.9, true);
                self.cam.add_trauma(0.1);
                e.knock = 160.0;
                self.sound("cannon", 0.7);
            }
        }
    }

    /// Damage an enemy; `dir` is the push direction.
    pub fn damage_enemy(&mut self, i: usize, dmg: f32, dir: f32, knockback: f32, from_ult: bool) {
        let charge_hit = self.bal.ultimate.charge_per_hit;
        let charge_kill = self.bal.ultimate.charge_per_kill;
        let Some(e) = self.enemies.get_mut(i) else {
            return;
        };
        if !e.active() {
            return;
        }
        let frozen_bonus = if e.frozen > 0.0 { 1.5 } else { 1.0 };
        e.hp -= dmg * frozen_bonus;
        e.flash = 1.0;
        e.squash.kick(-0.3);
        let kb_scale = if e.kind == EnemyKind::Heavy {
            0.25
        } else if e.kind == EnemyKind::Cannoneer {
            0.4
        } else {
            1.0
        };
        e.knock += dir * knockback * kb_scale;
        if e.frozen <= 0.0 && e.kind != EnemyKind::Heavy && e.state != EState::Windup {
            e.state = EState::Hurt;
            e.state_t = 0.0;
        }
        if !from_ult {
            self.ult.charge = (self.ult.charge + charge_hit).min(100.0);
        }
        let pos = e.center();
        let dead = e.hp <= 0.0;
        if dead {
            e.dying = 0.001;
            e.death_vel = vec2(
                dir * rand::gen_range(180.0, 320.0),
                -rand::gen_range(520.0, 720.0),
            );
            let was_frozen = e.frozen > 0.0;
            e.frozen = 0.0;
            let score = e.cfg.score;
            let summoned = e.summoned;
            self.stats.kills += 1;
            self.stats.score += score;
            if !from_ult {
                self.ult.charge = (self.ult.charge + charge_kill).min(100.0);
            }
            self.sound("squeak", 0.7);
            self.particles.puff(pos, 0.8, true);
            if was_frozen {
                self.particles.shards(pos, 10);
                self.sound("freeze", 0.6);
            }
            for _ in 0..3 {
                self.particles
                    .sparkle(pos, crate::rendering::palette::OLD_GOLD);
            }
            let drop_chance = if summoned { 4 } else { 9 };
            if rand::gen_range(0, 100) < drop_chance && self.pickups.len() < 4 {
                // one drop in six is a golden baursak (heals two hearts)
                let kind = if rand::gen_range(0, 6) == 0 { 1 } else { 0 };
                self.pickups.push(Pickup {
                    pos,
                    vel: vec2(dir * 80.0, -500.0),
                    t: 0.0,
                    kind,
                });
            }
        } else {
            self.sound("hit", 0.5);
        }
    }

    pub fn freeze_enemy(&mut self, i: usize, secs: f32) {
        if let Some(e) = self.enemies.get_mut(i) {
            if e.active() {
                let was = e.frozen > 0.0;
                e.frozen = e.frozen.max(secs);
                e.state = EState::Walk;
                if !was {
                    let c = e.center();
                    self.particles.sparkle(c, WHITE);
                }
            }
        }
    }
}
