//! SNOW BARRAGE — «Снежный Армагеддон».
//! Windup (stance, vortex, zoom) → barrage (balls spawned on the throw frames
//! of the storyboard animation, homing, freezing) → finale (giant snowball
//! rolled across the arena, explosion, new drifts, fort repair) → recover.

use crate::animation::Animator;
use crate::projectiles::{ProjKind, Projectile, Team};
use crate::world::World;
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UltPhase {
    #[default]
    Idle,
    Windup,
    Barrage,
    Finale,
    Recover,
}

#[derive(Clone, Copy, Debug)]
pub struct GiantBall {
    pub x: f32,
    pub rot: f32,
    pub speed: f32,
    pub end_x: f32,
    pub hit: [u32; 64],
    pub hits: usize,
    pub boss_hit: bool,
}

#[derive(Clone, Debug)]
pub struct Ultimate {
    pub charge: f32,
    pub active: bool,
    pub phase: UltPhase,
    pub t: f32,
    pub phase_t: f32,
    pub anim: Animator,
    pub giant: Option<GiantBall>,
    pub vortex: f32,
    pub ready_announced: bool,
    pub throws: u32,
    pub explosion_t: f32,
    pub explosion_x: f32,
    /// hero performing the barrage
    pub owner: usize,
    /// seconds the gauge has been full (computer partners leave it to people first)
    pub ready_t: f32,
}

impl Default for Ultimate {
    fn default() -> Self {
        Ultimate {
            charge: 0.0,
            active: false,
            phase: UltPhase::Idle,
            t: 0.0,
            phase_t: 0.0,
            anim: Animator::new("ult_windup"),
            giant: None,
            vortex: 0.0,
            ready_announced: false,
            throws: 0,
            explosion_t: 0.0,
            explosion_x: 0.0,
            owner: 0,
            ready_t: 0.0,
        }
    }
}

impl Ultimate {
    pub fn ready(&self) -> bool {
        self.charge >= 100.0 && !self.active
    }
}

impl World {
    pub fn try_ultimate(&mut self, pi: usize) -> bool {
        if !self.ult.ready() || !self.players[pi].alive() || self.outcome.is_some() {
            return false;
        }
        self.ult.owner = pi;
        let clips = self.clips.clone();
        let u = &mut self.ult;
        u.active = true;
        u.charge = 0.0;
        u.phase = UltPhase::Windup;
        u.t = 0.0;
        u.phase_t = 0.0;
        u.throws = 0;
        u.ready_announced = false;
        u.anim.force(&clips, "ult_windup");
        let p = &mut self.players[pi];
        p.pushing = None;
        p.collecting = false;
        p.invuln = p.invuln.max(4.5);
        self.cam.zoom_target = 1.18;
        self.stats.ults += 1;
        self.sound("ult_charge", 1.0);
        self.frost_flash = 0.35;
        true
    }

    pub fn update_ultimate(&mut self, dt: f32) {
        if !self.ult.active {
            if self.ult.charge >= 100.0 {
                self.ult.ready_t += dt;
            } else {
                self.ult.ready_t = 0.0;
            }
            if self.ult.charge >= 100.0 && !self.ult.ready_announced {
                self.ult.ready_announced = true;
                self.banner("ult_ready", "", 2.5, false);
                self.sound("fanfare", 0.5);
            }
            self.update_giant(dt);
            return;
        }
        let clips = self.clips.clone();
        self.ult.t += dt;
        self.ult.phase_t += dt;
        self.ult.vortex += dt;
        let owner = self.ult.owner.min(self.players.len() - 1);
        let hero = self.players[owner].body.pos;
        let events = self.ult.anim.update(&clips, dt);
        // swirl of snow around the hero
        if self.ult.phase == UltPhase::Windup || self.ult.phase == UltPhase::Barrage {
            for _ in 0..2 {
                let a = self.ult.vortex * 7.0 + rand::gen_range(0.0, 6.28);
                let r = rand::gen_range(70.0, 130.0);
                let c = hero - vec2(0.0, 80.0);
                self.particles.spawn(crate::particles::Particle {
                    pos: c + vec2(a.cos() * r, a.sin() * r * 0.6),
                    vel: vec2(-a.sin(), a.cos() * 0.6) * 420.0,
                    life: 0.35,
                    max_life: 0.35,
                    sprite: "flake",
                    size: rand::gen_range(0.3, 0.6),
                    front: true,
                    ..Default::default()
                });
            }
        }
        for e in events {
            match e.as_str() {
                "vortex" => {
                    self.cam.add_trauma(0.15);
                }
                "throw" => self.ult_throw(),
                "push" => self.launch_giant(),
                _ => {}
            }
        }
        match self.ult.phase {
            UltPhase::Windup => {
                if self.ult.anim.finished {
                    self.ult.phase = UltPhase::Barrage;
                    self.ult.phase_t = 0.0;
                    self.ult.anim.force(&clips, "ult_barrage");
                    self.cam.zoom_target = 1.06;
                    self.sound("wind", 0.5);
                }
            }
            UltPhase::Barrage => {
                if self.ult.phase_t > 1.95 {
                    self.ult.phase = UltPhase::Finale;
                    self.ult.phase_t = 0.0;
                    self.ult.anim.force(&clips, "ult_finale");
                    self.cam.zoom_target = 1.0;
                }
            }
            UltPhase::Finale => {
                if self.ult.anim.finished && self.ult.phase_t > 0.85 {
                    self.ult.phase = UltPhase::Recover;
                    self.ult.phase_t = 0.0;
                    self.ult.anim.force(&clips, "ult_recover");
                }
            }
            UltPhase::Recover => {
                if self.ult.phase_t > 0.45 {
                    self.ult.phase = UltPhase::Idle;
                    self.ult.active = false;
                    self.cam.zoom_target = 1.0;
                    self.players[owner].invuln = 0.6;
                }
            }
            UltPhase::Idle => {}
        }
        self.update_giant(dt);
    }

    fn ult_throw(&mut self) {
        let me = &self.players[self.ult.owner.min(self.players.len() - 1)];
        let facing = me.facing;
        let hand = me.body.pos + vec2(facing * 60.0, -95.0);
        self.ult.throws += 1;
        let ball_damage = self.bal.ultimate.ball_damage;
        // pick targets: on-screen mice first, then the king, then the field
        let left = self.cam.left() - 40.0;
        let right = self.cam.right() + 200.0;
        let mut targets: Vec<(u32, Vec2)> = self
            .enemies
            .iter()
            .filter(|e| e.active() && e.pos.x > left && e.pos.x < right)
            .map(|e| (e.id, e.center()))
            .collect();
        let n = 3;
        for k in 0..n {
            let size = rand::gen_range(0.2, 1.0);
            let (tid, to) = if !targets.is_empty() {
                let i = rand::gen_range(0, targets.len());
                let t = targets[i];
                if targets.len() > 2 {
                    targets.swap_remove(i);
                }
                (Some(t.0), t.1)
            } else if let Some(b) = self.boss.as_ref().filter(|b| b.targetable()) {
                (
                    None,
                    b.center() + vec2(rand::gen_range(-80.0, 80.0), rand::gen_range(-120.0, 60.0)),
                )
            } else {
                (
                    None,
                    vec2(
                        hand.x + facing * rand::gen_range(300.0, 900.0),
                        self.ground() - rand::gen_range(20.0, 200.0),
                    ),
                )
            };
            let dir = (to - hand).normalize_or_zero();
            let curve =
                vec2(0.0, -rand::gen_range(100.0, 380.0)) + vec2(0.0, (k as f32 - 1.0) * 120.0);
            let mut p = Projectile::new(
                hand,
                dir * rand::gen_range(1000.0, 1350.0) + curve,
                ProjKind::UltBall(size),
                Team::Ally,
                ball_damage * (0.6 + size),
            );
            p.target = tid;
            self.projectiles.push(p);
        }
        if let Some(b) = self.boss.as_mut() {
            b.apply_freeze(self.bal.ultimate.boss_freeze_time / 6.0);
        }
        self.particles.puff(hand, 0.4, true);
        self.sound("shoot", 0.7);
    }

    fn launch_giant(&mut self) {
        let me = &self.players[self.ult.owner.min(self.players.len() - 1)];
        let x = me.body.pos.x + me.facing.max(0.0) * 80.0 + 60.0;
        let end_x = (self.cam.right() + 300.0).min(self.bal.world.width + 200.0);
        self.ult.giant = Some(GiantBall {
            x,
            rot: 0.0,
            speed: 1500.0,
            end_x,
            hit: [0; 64],
            hits: 0,
            boss_hit: false,
        });
        self.sound("roll", 1.0);
        self.cam.add_trauma(0.3);
    }

    fn update_giant(&mut self, dt: f32) {
        self.ult.explosion_t = (self.ult.explosion_t - dt).max(0.0);
        let Some(mut gb) = self.ult.giant else { return };
        let g = self.ground();
        gb.x += gb.speed * dt;
        gb.rot += gb.speed * dt / 110.0;
        let r = 120.0;
        let fin = self.bal.ultimate.finale_damage;
        let freeze = self.bal.ultimate.freeze_time;
        // bowl through everything
        let hits: Vec<usize> = self
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.active() && (e.pos.x - gb.x).abs() < r && !gb.hit[..gb.hits].contains(&e.id)
            })
            .map(|(i, _)| i)
            .collect();
        for i in hits {
            let id = self.enemies[i].id;
            if gb.hits < 64 {
                gb.hit[gb.hits] = id;
                gb.hits += 1;
            }
            self.damage_enemy(i, fin, 1.0, 600.0, true);
            self.freeze_enemy(i, freeze);
        }
        if !gb.boss_hit
            && self
                .boss
                .as_ref()
                .map(|b| b.hit_test(vec2(gb.x, g - r), r))
                .unwrap_or(false)
        {
            gb.boss_hit = true;
            let dmg = fin * 3.0 * self.bal.ultimate.boss_damage_scale;
            self.damage_boss(dmg, vec2(gb.x, g - r));
            if let Some(b) = self.boss.as_mut() {
                b.apply_freeze(self.bal.ultimate.boss_freeze_time);
            }
            gb.end_x = gb.end_x.min(gb.x + 40.0);
        }
        if rand::gen_range(0.0, 1.0) < 0.8 {
            self.particles
                .trail(vec2(gb.x - 60.0, g), vec2(-300.0, 0.0));
        }
        if gb.x >= gb.end_x {
            self.ult.giant = None;
            self.ult_explosion(gb.x.min(self.bal.world.width - 100.0));
        } else {
            self.ult.giant = Some(gb);
        }
    }

    fn ult_explosion(&mut self, x: f32) {
        let g = self.ground();
        self.ult.explosion_t = 0.9;
        self.ult.explosion_x = x;
        self.cam.add_trauma(0.9);
        self.cam.hit_stop(0.08);
        self.frost_flash = 0.6;
        self.sound("ult_boom", 1.0);
        self.particles.snow_burst(vec2(x, g - 60.0), 40, 900.0, g);
        for _ in 0..8 {
            self.particles
                .shards(vec2(x + rand::gen_range(-120.0, 120.0), g - 80.0), 2);
        }
        // every regular mouse is frozen; the field gets fresh drifts
        let freeze = self.bal.ultimate.freeze_time;
        for i in 0..self.enemies.len() {
            self.freeze_enemy(i, freeze);
        }
        let max = self.bal.snow.drift_max;
        for d in self.drifts.iter_mut() {
            d.amount = (d.amount + max * 0.5).min(d.max);
            d.shake = 1.0;
        }
        let left = self.cam.left() + 150.0;
        let right = self.cam.right() - 150.0;
        for _ in 0..2 {
            let nx = rand::gen_range(left, right).clamp(600.0, self.bal.world.width - 200.0);
            if self.drifts.iter().all(|d| (d.x - nx).abs() > 160.0) && self.drifts.len() < 10 {
                self.drifts
                    .push(crate::snow::Drift::new(nx, max * 0.8, max));
            }
        }
        self.repair_structures(self.bal.ultimate.repair_fraction);
        self.refreeze_all();
    }
}
