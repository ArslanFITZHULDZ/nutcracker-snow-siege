//! Snow — the heart of the game: drifts (resource that shrinks and regrows in
//! snowfall), ice zones (sliding) that melt into puddles and refreeze, the
//! rolling snowball that grows on snow, and footprints.

use crate::world::World;
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Drift {
    pub x: f32,
    pub amount: f32,
    pub max: f32,
    pub shake: f32,
    pub bonus: f32,
}

impl Drift {
    pub fn new(x: f32, amount: f32, max: f32) -> Drift {
        Drift {
            x,
            amount,
            max,
            shake: 0.0,
            bonus: 0.0,
        }
    }
    pub fn fill(&self) -> f32 {
        (self.amount / self.max).clamp(0.0, 1.0)
    }
    pub fn radius(&self) -> f32 {
        30.0 + 50.0 * self.fill()
    }
}

/// Ice on the ground. `water` 0 = solid ice, 1 = puddle.
#[derive(Clone, Copy, Debug)]
pub struct IceZone {
    pub x0: f32,
    pub x1: f32,
    pub water: f32,
    pub refreeze_t: f32,
    pub temporary: bool,
    pub age: f32,
}

impl IceZone {
    pub fn new(x0: f32, x1: f32, temporary: bool) -> IceZone {
        IceZone {
            x0,
            x1,
            water: 0.0,
            refreeze_t: 0.0,
            temporary,
            age: 0.0,
        }
    }
    pub fn frozen(&self) -> bool {
        self.water < 0.5
    }
    /// A puddle that will refreeze into ice.
    pub fn puddle(x: f32, w: f32) -> IceZone {
        IceZone {
            x0: x - w * 0.5,
            x1: x + w * 0.5,
            water: 1.0,
            refreeze_t: 0.0,
            temporary: true,
            age: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RollBall {
    pub pos: Vec2,
    pub radius: f32,
    pub vel: f32,
    pub rot: f32,
    pub pushed: bool,
    pub life: f32,
    pub hit_cd: f32,
    pub alive: bool,
    pub giant: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub x: f32,
    pub y_off: f32,
    pub age: f32,
    pub dir: f32,
}

impl World {
    pub fn update_snow(&mut self, dt: f32) {
        let sc = self.bal.snow.clone();
        let regen =
            sc.drift_regen + (sc.drift_regen_storm - sc.drift_regen) * self.storm.clamp(0.0, 1.0);
        for d in self.drifts.iter_mut() {
            d.amount = (d.amount + regen * dt + d.bonus * dt).min(d.max);
            d.bonus = (d.bonus - dt * 2.0).max(0.0);
            d.shake = (d.shake - dt * 4.0).max(0.0);
        }
        // ice / puddles
        let refreeze = sc.puddle_refreeze;
        let mut steam_at: Vec<Vec2> = Vec::new();
        let g = self.ground();
        for z in self.ice.iter_mut() {
            z.age += dt;
            if z.water > 0.0 {
                z.refreeze_t += dt;
                // colder in the storm: refreeze faster
                let speed = (1.0 + self.storm) / refreeze;
                if z.refreeze_t > 1.0 {
                    z.water = (z.water - speed * dt).max(0.0);
                }
                if z.water > 0.6 && rand::gen_range(0.0, 1.0) < dt * 2.0 {
                    steam_at.push(vec2(rand::gen_range(z.x0, z.x1), g));
                }
            }
        }
        for s in steam_at {
            self.particles.steam(s);
        }
        // merge too many temporary zones
        if self.ice.len() > 14 {
            if let Some(i) = self.ice.iter().position(|z| z.temporary) {
                self.ice.remove(i);
            }
        }
        for f in self.footprints.iter_mut() {
            f.age += dt * (0.08 + self.storm * 0.25);
        }
        self.footprints.retain(|f| f.age < 1.0);
        self.update_rolls(dt);
    }

    /// Melt ice under x (fire hits). Returns true if something melted.
    pub fn melt_ground(&mut self, x: f32, amount: f32) -> bool {
        let mut hit = false;
        for z in self.ice.iter_mut() {
            if x >= z.x0 - 20.0 && x <= z.x1 + 20.0 {
                z.water = (z.water + amount).min(1.0);
                z.refreeze_t = 0.0;
                hit = true;
            }
        }
        if hit {
            self.sound("melt", 0.6);
        }
        hit
    }

    /// Add a puddle (from a melted fort) that later refreezes into ice.
    pub fn add_puddle(&mut self, x: f32, w: f32) {
        for z in self.ice.iter_mut() {
            if x + w * 0.5 >= z.x0 && x - w * 0.5 <= z.x1 {
                z.x0 = z.x0.min(x - w * 0.5);
                z.x1 = z.x1.max(x + w * 0.5);
                z.water = 1.0;
                z.refreeze_t = 0.0;
                return;
            }
        }
        self.ice.push(IceZone::puddle(x, w));
    }

    /// Refreeze every puddle immediately (ultimate).
    pub fn refreeze_all(&mut self) {
        for z in self.ice.iter_mut() {
            z.water = 0.0;
        }
    }

    pub fn start_roll(&mut self, pi: usize) -> usize {
        let p = &self.players[pi];
        let r = self.bal.snow.roll_start_radius;
        let pos = vec2(p.body.pos.x + p.facing * (r + 40.0), self.ground() - r);
        self.rolls.push(RollBall {
            pos,
            radius: r,
            vel: 0.0,
            rot: 0.0,
            pushed: true,
            life: 0.0,
            hit_cd: 0.0,
            alive: true,
            giant: false,
        });
        self.rolls.len() - 1
    }

    pub fn launch_roll(&mut self, pi: usize, i: usize) {
        let pvx = self.players[pi].body.vel.x;
        let facing = self.players[pi].facing;
        let speed = self.bal.snow.roll_launch_speed;
        if let Some(b) = self.rolls.get_mut(i) {
            b.pushed = false;
            b.vel = facing * (speed + pvx.abs() * 0.5) * (0.8 + 0.4 * (b.radius / 60.0).min(1.0));
            self.sound("roll", 0.9);
        }
    }

    fn update_rolls(&mut self, dt: f32) {
        let sc = self.bal.snow.clone();
        let g = self.ground();
        // (ball index, pusher feet, facing, speed) for every hero pushing a ball
        let pushers: Vec<(usize, Vec2, f32, f32)> = self
            .players
            .iter()
            .filter_map(|p| p.pushing.map(|i| (i, p.body.pos, p.facing, p.body.vel.x)))
            .collect();
        let mut trail: Vec<(Vec2, f32)> = Vec::new();
        let mut to_drift: Vec<(f32, f32)> = Vec::new();
        for (i, b) in self.rolls.iter_mut().enumerate() {
            if !b.alive {
                continue;
            }
            b.life += dt;
            b.hit_cd = (b.hit_cd - dt).max(0.0);
            let old_x = b.pos.x;
            if let Some(&(_, ppos, facing, pvx)) = pushers.iter().find(|q| q.0 == i) {
                let target = ppos.x + facing * (b.radius + 34.0);
                b.pos.x += (target - b.pos.x) * (1.0 - (-dt * 18.0).exp());
                b.vel = pvx;
            } else {
                let on_ice = self
                    .ice
                    .iter()
                    .any(|z| z.frozen() && b.pos.x >= z.x0 && b.pos.x <= z.x1);
                let fr = if on_ice {
                    sc.roll_friction * 0.1
                } else {
                    sc.roll_friction
                };
                b.vel = crate::physics::approach(b.vel, 0.0, fr * dt);
                b.pos.x += b.vel * dt;
                if b.vel.abs() < 30.0 || b.pos.x < 80.0 || b.pos.x > self.bal.world.width - 40.0 {
                    b.alive = false;
                    to_drift.push((b.pos.x, b.radius));
                }
            }
            let dx = (b.pos.x - old_x).abs();
            let on_ice = self
                .ice
                .iter()
                .any(|z| z.frozen() && b.pos.x >= z.x0 && b.pos.x <= z.x1);
            if !on_ice && !b.giant {
                b.radius = (b.radius + dx * sc.roll_growth).min(sc.roll_max_radius);
            }
            // roll over drifts: absorb snow
            for d in self.drifts.iter_mut() {
                if (d.x - b.pos.x).abs() < d.radius() * 0.6 && d.amount > 1.0 && !b.giant {
                    let take = (40.0 * dt).min(d.amount);
                    d.amount -= take;
                    d.shake = 1.0;
                    b.radius = (b.radius + take * 0.35).min(sc.roll_max_radius);
                }
            }
            b.pos.y = g - b.radius;
            b.rot += (b.pos.x - old_x) / b.radius.max(1.0);
            if dx > 0.5 && rand::gen_range(0.0, 1.0) < 0.6 {
                trail.push((vec2(b.pos.x, g), b.vel));
            }
        }
        for (p, v) in trail {
            self.particles.trail(p, vec2(-v * 0.15, 0.0));
        }
        for (x, r) in to_drift {
            self.particles.snow_burst(vec2(x, g - r), 10, 300.0, g);
            self.sound("crunch", 0.6);
            // the ball's snow returns to the field
            if let Some(d) = self
                .drifts
                .iter_mut()
                .min_by(|a, b| (a.x - x).abs().partial_cmp(&(b.x - x).abs()).unwrap())
            {
                if (d.x - x).abs() < 220.0 {
                    d.amount = (d.amount + r * 0.4).min(d.max);
                }
            }
        }
        for p in self.players.iter_mut() {
            if let Some(i) = p.pushing {
                if i >= self.rolls.len() || !self.rolls[i].alive {
                    p.pushing = None;
                }
            }
        }
        // compact dead balls only when none is being pushed (indices stay valid)
        if self.players.iter().all(|p| p.pushing.is_none()) {
            self.rolls.retain(|b| b.alive);
        }
    }
}
