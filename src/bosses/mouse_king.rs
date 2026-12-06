//! The Mouse King — three phases driven by a finite state machine.
//!
//! Phase 1 «The King»: sabre slashes, leaps with shockwaves, summons, taunts,
//!   smashes forts in his way.
//! Phase 2 «Seven Heads»: six extra heads sprout and attack independently
//!   (fire spit, ice volley), snow vortexes, stronger summons.
//! Phase 3 «The White Curse»: a hulking snow monster; icicle rain, spike lines,
//!   blizzard breath, platforms collapse, mice storm the castle.
//! Every dangerous move is telegraphed. Freeze-resistant.

use crate::animation::{Animator, ClipLibrary, Spring, Squash};
use crate::config::Balance;
use crate::enemies::EnemyKind;
use crate::physics::Aabb;
use crate::projectiles::{ballistic, ProjKind, Projectile, Team};
use crate::world::{Hazard, HazardKind, World};
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KState {
    Enter,
    Idle,
    Walk,
    SlashWindup,
    Slash,
    LeapPrep,
    Leap,
    Land,
    Summon,
    Taunt,
    Transform,
    Curse,
    Dying,
    Dead,
}

#[derive(Clone, Copy, Debug)]
pub struct Head {
    /// offset from the neck anchor, animated
    pub base: Vec2,
    pub grow: f32,
    pub phase: f32,
    pub cooldown: f32,
    pub windup: f32,
    pub frame: u8,
    pub flash: f32,
    pub kind: u8,
    pub sway: Spring,
}

pub struct MouseKing {
    pub pos: Vec2,
    pub vel: Vec2,
    pub hp: f32,
    pub max_hp: f32,
    pub phase: u8,
    pub state: KState,
    pub t: f32,
    pub facing: f32,
    pub anim: Animator,
    pub squash: Squash,
    pub cape: f32,
    pub flash: f32,
    pub freeze: f32,
    pub heads: Vec<Head>,
    pub attack_i: u32,
    pub cooldown: f32,
    pub leap_from: Vec2,
    pub leap_to: Vec2,
    pub summon_cd: f32,
    pub vortex_cd: f32,
    pub curse: f32,
    pub breath: f32,
    pub icicle_cd: f32,
    pub spike_cd: f32,
    pub scale: f32,
    pub invuln: f32,
    pub smash_cd: f32,
    pub taunt_laughed: bool,
    pub slash_done: bool,
    pub death_t: f32,
    pub phase_banner: u8,
}

impl MouseKing {
    pub fn new(bal: &Balance, clips: &ClipLibrary, x: f32, ground: f32) -> MouseKing {
        let mut anim = Animator::new("king_walk");
        anim.force(clips, "king_walk");
        let mut heads = Vec::new();
        let offsets = [
            vec2(-150.0, -40.0),
            vec2(150.0, -50.0),
            vec2(-95.0, -150.0),
            vec2(105.0, -160.0),
            vec2(-200.0, -120.0),
            vec2(200.0, -135.0),
        ];
        for (i, o) in offsets.iter().enumerate() {
            heads.push(Head {
                base: *o,
                grow: 0.0,
                phase: i as f32 * 1.3,
                cooldown: 2.0 + i as f32 * 0.9,
                windup: 0.0,
                frame: (i % 6) as u8 + 1,
                flash: 0.0,
                kind: (i % 2) as u8,
                sway: Spring::default(),
            });
        }
        MouseKing {
            pos: vec2(x, ground),
            vel: Vec2::ZERO,
            hp: bal.boss.hp,
            max_hp: bal.boss.hp,
            phase: 1,
            state: KState::Enter,
            t: 0.0,
            facing: -1.0,
            anim,
            squash: Squash::default(),
            cape: 0.0,
            flash: 0.0,
            freeze: 0.0,
            heads,
            attack_i: 0,
            cooldown: 1.0,
            leap_from: Vec2::ZERO,
            leap_to: Vec2::ZERO,
            summon_cd: 6.0,
            vortex_cd: 6.0,
            curse: 0.0,
            breath: 0.0,
            icicle_cd: 3.0,
            spike_cd: 6.0,
            scale: bal.boss.scale,
            invuln: 0.0,
            smash_cd: 0.0,
            taunt_laughed: false,
            slash_done: false,
            death_t: 0.0,
            phase_banner: 1,
        }
    }

    pub fn body_size(&self) -> Vec2 {
        let s = self.scale * (1.0 + self.curse * 0.35);
        vec2(230.0 * s, 360.0 * s)
    }

    pub fn body_box(&self) -> Aabb {
        let s = self.body_size();
        Aabb::from_feet(self.pos, s.x, s.y)
    }

    pub fn center(&self) -> Vec2 {
        self.pos - vec2(0.0, self.body_size().y * 0.5)
    }

    pub fn targetable(&self) -> bool {
        !matches!(self.state, KState::Dying | KState::Dead | KState::Enter)
    }

    pub fn defeated(&self) -> bool {
        self.state == KState::Dead
    }

    /// Neck anchor for the extra heads.
    pub fn neck(&self) -> Vec2 {
        self.pos - vec2(0.0, self.body_size().y * 0.78)
    }

    pub fn head_pos(&self, h: &Head) -> Vec2 {
        let bob = vec2(
            (self.t * 1.7 + h.phase).sin() * 14.0,
            (self.t * 2.3 + h.phase).cos() * 10.0,
        );
        self.neck() + (h.base * (1.0 + self.curse * 0.25) + bob + vec2(h.sway.pos, 0.0)) * h.grow
    }

    pub fn hit_test(&self, p: Vec2, r: f32) -> bool {
        if !self.targetable() {
            return false;
        }
        if self.body_box().circle_hit(p, r) {
            return true;
        }
        self.phase >= 2
            && self
                .heads
                .iter()
                .any(|h| h.grow > 0.6 && self.head_pos(h).distance(p) < 60.0 + r)
    }

    pub fn hit_box_overlap(&self, b: &Aabb) -> bool {
        self.targetable() && self.body_box().overlaps(b)
    }

    pub fn apply_freeze(&mut self, secs: f32) {
        // freeze-resistant: barely affected in phase 3
        let s = if self.phase >= 3 { secs * 0.3 } else { secs };
        self.freeze = (self.freeze + s).min(0.9);
    }

    fn set(&mut self, s: KState) {
        self.state = s;
        self.t = 0.0;
        self.slash_done = false;
    }
}

impl World {
    pub fn damage_boss(&mut self, dmg: f32, at: Vec2) {
        let (p2, p3) = (self.bal.boss.phase2_at, self.bal.boss.phase3_at);
        let charge = self.bal.ultimate.charge_per_hit * 0.5;
        let Some(b) = self.boss.as_mut() else { return };
        if !b.targetable() || b.invuln > 0.0 || matches!(b.state, KState::Transform) {
            return;
        }
        b.hp -= dmg;
        b.flash = 1.0;
        b.squash.kick(-0.06);
        let frac = b.hp / b.max_hp;
        self.ult.charge = (self.ult.charge + charge).min(100.0);
        self.stats.score += (dmg * 2.0) as u32;
        let mut transform_to = None;
        if b.phase == 1 && frac <= p2 {
            transform_to = Some(2);
        } else if b.phase == 2 && frac <= p3 {
            transform_to = Some(3);
        }
        if b.hp <= 0.0 {
            b.hp = 0.0;
            b.set(KState::Dying);
            self.cam.add_trauma(1.0);
            self.cam.hit_stop(0.25);
            self.sound("roar", 1.0);
            self.hazards.clear();
            return;
        }
        if let Some(ph) = transform_to {
            b.phase = ph;
            b.set(KState::Transform);
            b.invuln = 2.6;
            self.hazards
                .retain(|h| h.kind == HazardKind::LandingMark && false);
            self.cam.add_trauma(0.6);
            self.sound("roar", 1.0);
        }
        let _ = at;
        if rand::gen_range(0, 4) == 0 {
            self.sound("hit", 0.5);
        }
    }

    pub fn update_boss(&mut self, dt: f32) {
        let Some(mut b) = self.boss.take() else {
            return;
        };
        let g = self.ground();
        let clips = self.clips.clone();
        // the king hunts the hero nearest to him
        let ppos = self.players[self.nearest_player(b.pos.x)].body.pos;
        b.t += dt;
        b.flash = (b.flash - dt * 5.0).max(0.0);
        b.invuln = (b.invuln - dt).max(0.0);
        b.squash.update(dt);
        b.cape += dt * (2.0 + b.vel.x.abs() * 0.01);
        b.smash_cd = (b.smash_cd - dt).max(0.0);
        b.breath = (b.breath - dt).max(0.0);
        let speed = self.bal.boss.move_speed * if b.phase == 3 { 0.7 } else { 1.0 };
        // freeze slows rather than stops the king
        let tscale = if b.freeze > 0.0 {
            b.freeze -= dt;
            0.35
        } else {
            1.0
        };
        let dts = dt * tscale;
        if b.state != KState::Dying && b.state != KState::Dead {
            b.facing = if ppos.x < b.pos.x { -1.0 } else { 1.0 };
        }
        // phase banners
        if b.phase != b.phase_banner && b.state == KState::Transform && b.t > 0.2 {
            b.phase_banner = b.phase;
            let key = if b.phase == 2 {
                "boss_phase2"
            } else {
                "boss_phase3"
            };
            self.banner(key, "", 2.6, true);
        }
        b.cooldown -= dts;
        b.summon_cd -= dts;
        let min_x = self.bal.world.castle_x + 260.0;
        let max_x = self.bal.world.width - 140.0;

        match b.state {
            KState::Enter => {
                b.anim.play(&clips, "king_walk");
                b.pos.x -= 170.0 * dt;
                b.vel.x = -170.0;
                if b.pos.x < self.bal.world.width - 320.0 {
                    b.set(KState::Taunt);
                    b.anim.force(&clips, "king_taunt");
                    self.sound("laugh", 1.0);
                    b.vel.x = 0.0;
                }
            }
            KState::Idle => {
                b.anim.play(&clips, "king_idle");
                b.vel.x = 0.0;
                if b.cooldown <= 0.0 {
                    self.boss_choose(&mut b);
                }
            }
            KState::Walk => {
                b.anim.play(&clips, "king_walk");
                let target = (ppos.x - b.facing * 170.0).clamp(min_x, max_x);
                let dir = (target - b.pos.x).signum();
                b.vel.x = dir * speed;
                b.pos.x += b.vel.x * dts;
                // smash forts he walks into
                if b.smash_cd <= 0.0 {
                    let bb = b.body_box();
                    let hits: Vec<usize> = self
                        .structures
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| s.alive && s.aabb(g).overlaps(&bb))
                        .map(|(i, _)| i)
                        .collect();
                    if !hits.is_empty() {
                        b.smash_cd = 0.8;
                        b.squash.kick(-0.15);
                        for i in hits {
                            self.damage_structure(i, 30.0, false);
                        }
                        self.cam.add_trauma(0.25);
                    }
                }
                if (b.pos.x - ppos.x).abs() < 260.0 || b.t > 2.6 || (target - b.pos.x).abs() < 8.0 {
                    if (b.pos.x - ppos.x).abs() < 300.0 {
                        b.set(KState::SlashWindup);
                        b.anim.force(&clips, "king_slash");
                        b.anim.speed = 0.0;
                    } else {
                        b.set(KState::Idle);
                        b.cooldown = 0.3;
                    }
                }
            }
            KState::SlashWindup => {
                b.vel.x = 0.0;
                // anticipation: sword raised (frame 0 held), then the strike
                if b.t > 0.75 {
                    b.set(KState::Slash);
                    b.anim.speed = 1.0;
                    b.anim.force(&clips, "king_slash");
                    b.anim.frame = 1;
                    b.anim.time = 1.0 / 3.0;
                    b.squash.kick(-0.2);
                    b.pos.x += b.facing * 40.0;
                }
            }
            KState::Slash => {
                if !b.slash_done {
                    b.slash_done = true;
                    let reach = 330.0 * b.scale;
                    let hb =
                        Aabb::from_feet(b.pos + vec2(b.facing * reach * 0.5, 0.0), reach, 260.0);
                    for pi in 0..self.players.len() {
                        if self.players[pi].alive() && hb.overlaps(&self.players[pi].hurtbox()) {
                            let d = self.bal.boss.slash_damage;
                            self.hurt_player(pi, d, b.pos.x, false);
                        }
                    }
                    let hits: Vec<usize> = self
                        .structures
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| s.alive && s.aabb(g).overlaps(&hb))
                        .map(|(i, _)| i)
                        .collect();
                    for i in hits {
                        self.damage_structure(i, 40.0, false);
                    }
                    self.particles.spawn(crate::particles::Particle {
                        pos: b.pos + vec2(b.facing * 170.0, -150.0),
                        life: 0.22,
                        max_life: 0.22,
                        sprite: "slash",
                        size: 2.2,
                        rot: if b.facing < 0.0 {
                            std::f32::consts::PI
                        } else {
                            0.0
                        },
                        front: true,
                        ..Default::default()
                    });
                    self.cam.add_trauma(0.3);
                    self.sound("slash", 1.0);
                }
                if b.t > 0.6 {
                    b.set(KState::Idle);
                    b.cooldown = 0.9;
                }
            }
            KState::LeapPrep => {
                b.vel.x = 0.0;
                b.anim.play(&clips, "king_idle");
                if b.t < dt * 1.5 {
                    b.squash.kick(-0.3);
                    b.leap_from = b.pos;
                    b.leap_to = vec2(ppos.x.clamp(min_x, max_x), g);
                    self.hazards.push(Hazard {
                        kind: HazardKind::LandingMark,
                        pos: b.leap_to,
                        dir: 0.0,
                        t: 0.0,
                        warn: 0.0,
                        life: 1.6,
                        hit: false,
                        mask: 0,
                        speed: 0.0,
                    });
                }
                if b.t > 0.6 {
                    b.set(KState::Leap);
                    b.anim.force(&clips, "king_leap");
                    b.squash.kick(0.35);
                    self.sound("jump", 1.0);
                }
            }
            KState::Leap => {
                let dur = 0.9;
                let k = (b.t / dur).min(1.0);
                b.pos.x = b.leap_from.x + (b.leap_to.x - b.leap_from.x) * k;
                b.pos.y = g - (k * std::f32::consts::PI).sin() * 330.0;
                if k >= 1.0 {
                    b.pos.y = g;
                    b.set(KState::Land);
                    b.squash.kick(-0.4);
                    self.cam.add_trauma(0.6);
                    self.sound("ult_boom", 0.6);
                    self.particles.snow_burst(b.pos, 30, 700.0, g);
                    for dir in [-1.0, 1.0] {
                        self.hazards.push(Hazard {
                            kind: HazardKind::Shockwave,
                            pos: vec2(b.pos.x + dir * 120.0, g),
                            dir,
                            t: 0.0,
                            warn: 0.0,
                            life: 3.0,
                            hit: false,
                        mask: 0,
                            speed: 520.0,
                        });
                    }
                    let near: Vec<usize> = self
                        .structures
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| s.alive && (s.pos_x() - b.pos.x).abs() < 170.0)
                        .map(|(i, _)| i)
                        .collect();
                    for i in near {
                        self.damage_structure(i, 60.0, false);
                    }
                    for pi in 0..self.players.len() {
                        let q = self.players[pi].body.pos;
                        if (q.x - b.pos.x).abs() < 130.0 && q.y > g - 200.0 {
                            let d = self.bal.boss.contact_damage;
                            self.hurt_player(pi, d, b.pos.x, true);
                        }
                    }
                }
            }
            KState::Land => {
                b.anim.play(&clips, "king_idle");
                if b.t > 0.55 {
                    b.set(KState::Idle);
                    b.cooldown = 0.6;
                }
            }
            KState::Summon => {
                b.vel.x = 0.0;
                if b.t < dt * 1.5 {
                    b.anim.force(&clips, "king_summon");
                    self.sound("laugh", 0.9);
                }
                if b.t > 0.7 && b.t - dt <= 0.7 {
                    let count = match b.phase {
                        1 => 3,
                        2 => 4,
                        _ => 4,
                    };
                    for i in 0..count {
                        let kind = match (b.phase, i) {
                            (1, _) => EnemyKind::Runner,
                            (2, 0) => EnemyKind::Firebug,
                            (2, 1) => EnemyKind::Swordsman,
                            (3, 0) => EnemyKind::Heavy,
                            (3, 1) => EnemyKind::Musketeer,
                            _ => EnemyKind::Runner,
                        };
                        let x = self.bal.world.width + 40.0 + i as f32 * 60.0;
                        let id = self.spawn_enemy(kind, x);
                        if let Some(e) = self.enemies.iter_mut().find(|e| e.id == id) {
                            e.summoned = true;
                        }
                    }
                }
                if b.t > 1.5 {
                    b.set(KState::Idle);
                    b.cooldown = 0.6;
                    b.summon_cd = if b.phase == 1 { 13.0 } else { 10.0 };
                }
            }
            KState::Taunt => {
                b.vel.x = 0.0;
                b.anim.play(&clips, "king_taunt");
                if !b.taunt_laughed {
                    b.taunt_laughed = true;
                    self.sound("laugh", 0.9);
                }
                if b.t > 1.6 {
                    b.taunt_laughed = false;
                    b.set(KState::Idle);
                    b.cooldown = 0.4;
                }
            }
            KState::Transform => {
                b.vel.x = 0.0;
                b.anim.play(&clips, "king_roar");
                if rand::gen_range(0.0, 1.0) < 0.5 {
                    let c = b.center()
                        + vec2(
                            rand::gen_range(-150.0, 150.0),
                            rand::gen_range(-150.0, 150.0),
                        );
                    self.particles.puff(c, 0.8, true);
                }
                self.cam.add_trauma(dt * 0.8);
                if b.phase == 2 {
                    for h in b.heads.iter_mut() {
                        h.grow = ((b.t - 0.4 - h.phase * 0.12) / 1.0).clamp(0.0, 1.0);
                    }
                }
                if b.phase == 3 {
                    b.curse = (b.t / 2.4).min(1.0);
                    self.storm_target = 1.0;
                    self.frost_flash = self.frost_flash.max(0.25 * (1.0 - b.t / 2.6));
                    // the arena breaks apart
                    if b.t > 1.2 && b.t - dt <= 1.2 {
                        for p in self.platforms.iter_mut().skip(1) {
                            p.fall = 0.01;
                        }
                        self.cam.add_trauma(0.7);
                        self.sound("break", 1.0);
                    }
                }
                if b.t > 2.6 {
                    b.set(KState::Idle);
                    b.cooldown = 0.8;
                    if b.phase == 2 {
                        for h in b.heads.iter_mut() {
                            h.grow = 1.0;
                        }
                    }
                }
            }
            KState::Curse => {
                // phase-3 blizzard breath / roar
                b.anim.play(&clips, "king_roar");
                b.vel.x = 0.0;
                if b.t > 2.6 {
                    b.set(KState::Idle);
                    b.cooldown = 0.8;
                }
            }
            KState::Dying => {
                b.death_t += dt;
                b.anim.play(&clips, "king_hurt");
                b.flash = ((b.death_t * 14.0).sin() * 0.5 + 0.5) * 0.8;
                if rand::gen_range(0.0, 1.0) < 0.6 {
                    let c = b.center()
                        + vec2(
                            rand::gen_range(-160.0, 160.0),
                            rand::gen_range(-200.0, 150.0),
                        );
                    self.particles.snow_burst(c, 6, 400.0, g);
                    self.particles.puff(c, 0.9, true);
                }
                self.cam.add_trauma(dt * 1.2);
                for h in b.heads.iter_mut() {
                    h.grow = (h.grow - dt * 0.8).max(0.0);
                }
                if b.death_t > 2.4 {
                    b.set(KState::Dead);
                    self.particles.snow_burst(b.center(), 60, 1100.0, g);
                    for _ in 0..6 {
                        self.particles.shards(b.center(), 4);
                    }
                    self.cam.add_trauma(1.0);
                    self.frost_flash = 0.8;
                    self.sound("ult_boom", 1.0);
                }
            }
            KState::Dead => {}
        }
        if b.state != KState::Leap {
            b.pos.y = g;
        }
        b.pos.x = b.pos.x.clamp(min_x - 40.0, self.bal.world.width + 200.0);

        // heads act independently in phase 2+
        if b.phase >= 2 && b.targetable() && !matches!(b.state, KState::Transform) {
            let mut spawns: Vec<Projectile> = Vec::new();
            let target = ppos - vec2(0.0, 70.0);
            let neck = b.neck();
            let curse = b.curse;
            let tt = b.t;
            for (hi, h) in b.heads.iter_mut().enumerate() {
                h.flash = (h.flash - dt * 4.0).max(0.0);
                h.sway.update(0.0, 30.0, 4.0, dt);
                if h.grow < 0.9 {
                    continue;
                }
                h.cooldown -= dts;
                if h.windup > 0.0 {
                    h.windup -= dts;
                    if h.windup <= 0.0 {
                        let bob = vec2(
                            (tt * 1.7 + h.phase).sin() * 14.0,
                            (tt * 2.3 + h.phase).cos() * 10.0,
                        );
                        let hp = neck + (h.base * (1.0 + curse * 0.25) + bob) * h.grow;
                        h.sway.vel += -b.facing * 120.0;
                        if h.kind == 0 {
                            let time = ((hp.x - target.x).abs() / 520.0).clamp(0.7, 1.4);
                            spawns.push(Projectile::new(
                                hp,
                                ballistic(hp, target, time, 600.0),
                                ProjKind::BossFire,
                                Team::Enemy,
                                8.0,
                            ));
                        } else {
                            for k in -1..=1 {
                                let dir = (target - hp).normalize_or_zero();
                                let rot = Vec2::from_angle(k as f32 * 0.16);
                                spawns.push(Projectile::new(
                                    hp,
                                    rot.rotate(dir) * 520.0,
                                    ProjKind::BossIce,
                                    Team::Enemy,
                                    3.0,
                                ));
                            }
                        }
                        h.cooldown =
                            rand::gen_range(3.8, 6.0) * if b.phase == 3 { 1.3 } else { 1.0 };
                    }
                } else if h.cooldown <= 0.0 {
                    // only two heads may wind up at once (fairness)
                    h.windup = 0.7;
                    h.flash = 1.0;
                }
                let _ = hi;
            }
            // limit simultaneous windups
            let mut active = 0;
            for h in b.heads.iter_mut() {
                if h.windup > 0.0 {
                    active += 1;
                    if active > 2 {
                        h.windup = 0.0;
                        h.cooldown = 1.0;
                    }
                }
            }
            if !spawns.is_empty() {
                self.sound("fire", 0.6);
            }
            self.projectiles.extend(spawns);
        }
        // phase-3 ambient attacks
        if b.phase >= 3 && b.targetable() && b.state != KState::Transform {
            b.icicle_cd -= dts;
            b.spike_cd -= dts;
            if b.icicle_cd <= 0.0 {
                b.icicle_cd = rand::gen_range(4.0, 6.0);
                let n = 5;
                for k in 0..n {
                    let x = ppos.x
                        + (k as f32 - 2.0) * rand::gen_range(110.0, 170.0)
                        + rand::gen_range(-30.0, 30.0);
                    self.hazards.push(Hazard {
                        kind: HazardKind::Icicle,
                        pos: vec2(x, 0.0),
                        dir: 0.0,
                        t: -(k as f32) * 0.15,
                        warn: 1.0,
                        life: 3.0,
                        hit: false,
                        mask: 0,
                        speed: 0.0,
                    });
                }
            }
            if b.spike_cd <= 0.0 && b.state == KState::Idle {
                b.spike_cd = rand::gen_range(7.0, 9.0);
                self.hazards.push(Hazard {
                    kind: HazardKind::SpikeLine,
                    pos: vec2(b.pos.x - 140.0, g),
                    dir: -1.0,
                    t: 0.0,
                    warn: 0.9,
                    life: 8.0,
                    hit: false,
                        mask: 0,
                    speed: 430.0,
                });
                b.squash.kick(-0.2);
                self.sound("freeze", 0.8);
            }
        }
        // victims of the vortex
        let ev = b.anim.update(&clips, dt);
        let _ = ev;
        self.boss = Some(b);
    }

    fn boss_choose(&mut self, b: &mut MouseKing) {
        let clips = self.clips.clone();
        let ppos = self.players[self.nearest_player(b.pos.x)].body.pos;
        let dist = (ppos.x - b.pos.x).abs();
        b.attack_i += 1;
        let i = b.attack_i;
        if b.summon_cd <= 0.0 {
            b.set(KState::Summon);
            return;
        }
        match b.phase {
            1 => {
                if i % 4 == 0 {
                    b.set(KState::LeapPrep);
                } else if i % 7 == 3 {
                    b.set(KState::Taunt);
                    b.anim.force(&clips, "king_taunt");
                } else if dist < 300.0 {
                    b.set(KState::SlashWindup);
                    b.anim.force(&clips, "king_slash");
                    b.anim.speed = 0.0;
                } else {
                    b.set(KState::Walk);
                }
            }
            2 => {
                b.vortex_cd -= 1.0;
                if b.vortex_cd <= 0.0 {
                    b.vortex_cd = 3.0;
                    let x = b.pos.x - 180.0;
                    self.hazards.push(Hazard {
                        kind: HazardKind::Vortex,
                        pos: vec2(x, self.ground() - 120.0),
                        dir: -1.0,
                        t: 0.0,
                        warn: 1.0,
                        life: 7.0,
                        hit: false,
                        mask: 0,
                        speed: 190.0,
                    });
                    b.set(KState::Taunt);
                    b.anim.force(&clips, "king_taunt");
                    self.sound("wind", 0.9);
                } else if i % 3 == 0 {
                    b.set(KState::LeapPrep);
                } else if dist < 320.0 {
                    b.set(KState::SlashWindup);
                    b.anim.force(&clips, "king_slash");
                    b.anim.speed = 0.0;
                } else {
                    b.set(KState::Walk);
                }
            }
            _ => {
                if i % 4 == 1 {
                    b.set(KState::Curse);
                    b.breath = 2.4;
                    self.sound("wind", 1.0);
                    self.sound("roar", 0.8);
                } else if i % 4 == 3 {
                    b.set(KState::LeapPrep);
                } else if dist < 330.0 {
                    b.set(KState::SlashWindup);
                    b.anim.force(&clips, "king_slash");
                    b.anim.speed = 0.0;
                } else {
                    b.set(KState::Idle);
                    b.cooldown = 1.2;
                }
            }
        }
    }
}
