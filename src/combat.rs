//! Melee, rolling-snowball impacts and telegraphed hazards (boss attacks).

use crate::physics::Aabb;
use crate::projectiles::Team;
use crate::world::{HazardKind, World};
use macroquad::prelude::*;

impl World {
    pub fn player_slash_hit(&mut self, pi: usize) {
        if self.players[pi].slash_hit_done {
            return;
        }
        self.players[pi].slash_hit_done = true;
        let pc = self.bal.player.clone();
        let p = &self.players[pi];
        let f = p.facing;
        let center = p.body.pos + vec2(f * pc.slash_range * 0.55, -70.0);
        let hb = Aabb::from_center(center, pc.slash_range * 1.1, 150.0);
        self.sound("slash", 0.8);
        self.particles.spawn(crate::particles::Particle {
            pos: center + vec2(f * 10.0, -10.0),
            vel: vec2(f * 120.0, 0.0),
            life: 0.18,
            max_life: 0.18,
            sprite: "slash",
            size: 0.9,
            rot: if f < 0.0 { std::f32::consts::PI } else { 0.0 },
            front: true,
            ..Default::default()
        });
        let mut any = false;
        let targets: Vec<usize> = self
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| e.active() && e.hurtbox().overlaps(&hb))
            .map(|(i, _)| i)
            .collect();
        for i in targets {
            self.damage_enemy(i, pc.slash_damage, f, 330.0, false);
            any = true;
        }
        // deflect musket balls back at the mice
        for q in self.projectiles.iter_mut() {
            if q.alive && q.team == Team::Enemy && hb.circle_hit(q.pos, q.radius + 10.0) {
                q.team = Team::Ally;
                q.vel = vec2(f * q.vel.length().max(500.0), -40.0);
                q.damage = q.damage.max(2.0);
                any = true;
            }
        }
        for o in self.obstacles.iter_mut() {
            if o.alive
                && Aabb::from_feet(vec2(o.x, self.bal.world.ground_y), 90.0, 85.0).overlaps(&hb)
            {
                o.hp -= 1.0;
                o.shake = 1.0;
                any = true;
            }
        }
        if self
            .boss
            .as_ref()
            .map(|b| b.hit_box_overlap(&hb))
            .unwrap_or(false)
        {
            self.damage_boss(pc.slash_damage * 1.3, center);
            any = true;
        }
        if any {
            self.cam.hit_stop(0.045);
            self.cam.add_trauma(0.12);
            self.particles.spawn(crate::particles::Particle {
                pos: center,
                life: 0.14,
                max_life: 0.14,
                sprite: "hit_b",
                size: 0.55,
                front: true,
                ..Default::default()
            });
        }
        self.break_obstacles();
    }

    fn break_obstacles(&mut self) {
        let g = self.ground();
        let mut broke = Vec::new();
        for o in self.obstacles.iter_mut() {
            if o.alive && o.hp <= 0.0 {
                o.alive = false;
                broke.push(o.x);
            }
        }
        for x in broke {
            self.particles.puff(vec2(x, g - 40.0), 1.0, true);
            for _ in 0..4 {
                self.particles
                    .sparkle(vec2(x, g - 50.0), crate::rendering::palette::RED_COAT);
            }
            self.sound("break", 0.8);
        }
    }

    /// Rolling snowballs bowling through mice, crates and the boss.
    pub fn roll_collisions(&mut self) {
        let g = self.ground();
        let per_r = self.bal.snow.roll_damage_per_radius;
        for bi in 0..self.rolls.len() {
            let b = self.rolls[bi];
            if !b.alive || b.pushed && b.vel.abs() < 40.0 {
                continue;
            }
            if b.hit_cd > 0.0 {
                continue;
            }
            let speed_f = (b.vel.abs() / 500.0).clamp(0.4, 1.6);
            let dmg = b.radius * per_r * speed_f;
            let dir = b.vel.signum();
            let mut hit_any = false;
            let hits: Vec<usize> = self
                .enemies
                .iter()
                .enumerate()
                .filter(|(_, e)| e.active() && e.hurtbox().circle_hit(b.pos, b.radius))
                .map(|(i, _)| i)
                .collect();
            for i in hits {
                self.damage_enemy(i, dmg, dir, 300.0 + b.radius * 6.0, false);
                hit_any = true;
            }
            for o in self.obstacles.iter_mut() {
                if o.alive && (o.x - b.pos.x).abs() < 45.0 + b.radius {
                    o.hp -= b.radius / 10.0;
                    o.shake = 1.0;
                    hit_any = true;
                }
            }
            if self
                .boss
                .as_ref()
                .map(|k| k.hit_test(b.pos, b.radius))
                .unwrap_or(false)
            {
                // rolled snow is the king's weakness
                self.damage_boss(dmg * 2.0, b.pos);
                hit_any = true;
                self.rolls[bi].vel *= -0.3;
            }
            if hit_any {
                let rb = &mut self.rolls[bi];
                rb.hit_cd = 0.12;
                rb.radius *= 0.86;
                rb.vel *= 0.82;
                if rb.radius < 14.0 {
                    rb.alive = false;
                }
                let pos = rb.pos;
                let r = rb.radius;
                self.particles
                    .snow_burst(pos + vec2(dir * r, 0.0), 10, 340.0, g);
                self.cam.add_trauma(0.12 + r / 400.0);
                self.cam.hit_stop(0.03);
                self.sound("crunch", 0.9);
            }
        }
        self.break_obstacles();
    }

    pub fn update_hazards(&mut self, dt: f32) {
        self.roll_collisions();
        let g = self.ground();
        let mut hurts: Vec<(usize, i32, f32, bool)> = Vec::new();
        let mut fort_hits: Vec<(f32, f32, f32)> = Vec::new();
        let mut fx_bursts: Vec<Vec2> = Vec::new();
        let mut shards: Vec<Vec2> = Vec::new();
        // (index, feet, standing on the ground, hurtbox)
        let heroes: Vec<(usize, Vec2, bool, Aabb)> = self
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.alive())
            .map(|(i, p)| {
                (
                    i,
                    p.body.pos,
                    p.body.on_ground || p.body.pos.y > g - 30.0,
                    p.hurtbox(),
                )
            })
            .collect();
        let mut push = vec![0.0f32; self.players.len()];
        let mut sfx: Vec<&'static str> = Vec::new();
        for h in self.hazards.iter_mut() {
            h.t += dt;
            let live = h.t > h.warn;
            match h.kind {
                HazardKind::Icicle => {
                    if live {
                        let fall_t = h.t - h.warn;
                        let y = -60.0 + fall_t * fall_t * 2600.0;
                        if y >= g - 40.0 && !h.hit {
                            h.hit = true;
                            h.life = h.t + 0.05;
                            shards.push(vec2(h.pos.x, g - 20.0));
                            sfx.push("freeze");
                            for (pi, ppos, _, _) in &heroes {
                                if (ppos.x - h.pos.x).abs() < 55.0 {
                                    hurts.push((*pi, 1, h.pos.x, false));
                                }
                            }
                            fort_hits.push((h.pos.x, 60.0, 14.0));
                        }
                    }
                }
                HazardKind::Shockwave | HazardKind::SpikeLine => {
                    if live {
                        h.pos.x += h.dir * h.speed * dt;
                        if rand::gen_range(0.0, 1.0) < 0.7 {
                            fx_bursts.push(vec2(h.pos.x, g));
                        }
                        for (pi, ppos, p_ground, _) in &heroes {
                            let bit = 1u8 << pi;
                            if h.mask & bit == 0 && (ppos.x - h.pos.x).abs() < 40.0 && *p_ground {
                                h.mask |= bit;
                                hurts.push((
                                    *pi,
                                    1,
                                    h.pos.x - h.dir * 30.0,
                                    h.kind == HazardKind::SpikeLine,
                                ));
                            }
                        }
                        fort_hits.push((
                            h.pos.x,
                            30.0,
                            if h.kind == HazardKind::SpikeLine {
                                30.0 * dt * 10.0
                            } else {
                                20.0 * dt * 10.0
                            },
                        ));
                        if h.pos.x < 300.0 || h.pos.x > 2700.0 {
                            h.life = 0.0;
                        }
                    }
                }
                HazardKind::Vortex => {
                    if live {
                        h.pos.x += h.dir * h.speed * dt;
                        for (pi, ppos, _, hero_box) in &heroes {
                            let d = h.pos - (*ppos - vec2(0.0, 60.0));
                            if d.length() < 260.0 {
                                push[*pi] += d.x.signum() * 380.0 * (1.0 - d.length() / 260.0);
                            }
                            let bit = 1u8 << pi;
                            if hero_box.circle_hit(h.pos, 60.0) && h.mask & bit == 0 {
                                h.mask |= bit;
                                hurts.push((*pi, 1, h.pos.x, true));
                            }
                        }
                        if h.pos.x < 400.0 {
                            h.life = 0.0;
                        }
                    }
                }
                HazardKind::LandingMark => {}
            }
        }
        self.hazards.retain(|h| h.t < h.life);
        for s in shards {
            self.particles.shards(s, 8);
            self.particles.snow_burst(s, 6, 300.0, g);
        }
        for p in fx_bursts {
            self.particles.snow_burst(p, 2, 260.0, g);
        }
        for k in sfx {
            self.sound(k, 0.6);
        }
        for (pi, f) in push.iter().enumerate() {
            if f.abs() > 1.0 && !self.in_ult(pi) {
                self.players[pi].body.vel.x += f * dt * 4.0;
            }
        }
        for (x, r, dmg) in fort_hits {
            let near: Vec<usize> = self
                .structures
                .iter()
                .enumerate()
                .filter(|(_, s)| s.alive && (s.pos_x() - x).abs() < r + s.width() * 0.5)
                .map(|(i, _)| i)
                .collect();
            for i in near {
                self.damage_structure(i, dmg, false);
            }
        }
        for (pi, d, from, stun) in hurts {
            self.hurt_player(pi, d, from, stun);
        }
        // the white curse's blizzard breath pushes the heroes toward the castle
        if self.boss.as_ref().map(|b| b.breath > 0.0).unwrap_or(false) {
            for pi in 0..self.players.len() {
                if !self.in_ult(pi) && self.players[pi].alive() {
                    self.players[pi].body.vel.x -= 520.0 * dt;
                }
            }
        }
    }
}
