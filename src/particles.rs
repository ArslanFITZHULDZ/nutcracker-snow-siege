//! Pooled particles (snow puffs, shards, drops, steam, flames, stars) and the
//! multi-layer blizzard. Pools are fixed-size: no allocation during play.

use crate::assets::Assets;
use crate::rendering::{draw_frame, Sprite};
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: Vec2,
    pub vel: Vec2,
    pub life: f32,
    pub max_life: f32,
    pub sprite: &'static str,
    pub size: f32,
    pub grow: f32,
    pub rot: f32,
    pub spin: f32,
    pub color: Color,
    pub gravity: f32,
    pub drag: f32,
    pub front: bool,
    pub ground_y: f32,
}

impl Default for Particle {
    fn default() -> Self {
        Particle {
            pos: Vec2::ZERO,
            vel: Vec2::ZERO,
            life: 0.0,
            max_life: 1.0,
            sprite: "flake",
            size: 1.0,
            grow: 0.0,
            rot: 0.0,
            spin: 0.0,
            color: WHITE,
            gravity: 0.0,
            drag: 0.0,
            front: false,
            ground_y: 10_000.0,
        }
    }
}

pub struct Particles {
    pool: Vec<Particle>,
    alive: usize,
    pub cap: usize,
    pub density: f32,
}

impl Particles {
    pub fn new(cap: usize) -> Particles {
        Particles {
            pool: vec![Particle::default(); cap],
            alive: 0,
            cap,
            density: 1.0,
        }
    }

    pub fn set_cap(&mut self, cap: usize) {
        if cap != self.cap {
            self.pool.resize(cap, Particle::default());
            self.alive = self.alive.min(cap);
            self.cap = cap;
        }
    }

    pub fn clear(&mut self) {
        self.alive = 0;
    }

    pub fn count(&self) -> usize {
        self.alive
    }

    pub fn spawn(&mut self, p: Particle) {
        if self.alive < self.cap {
            self.pool[self.alive] = p;
            self.alive += 1;
        } else if self.cap > 0 {
            // recycle the oldest-looking slot
            let i = (p.pos.x.abs() as usize * 31 + p.pos.y.abs() as usize) % self.cap;
            self.pool[i] = p;
        }
    }

    /// Scale a requested particle count by the quality/effects density.
    pub fn n(&self, base: usize) -> usize {
        ((base as f32 * self.density).round() as usize).max(1)
    }

    pub fn update(&mut self, dt: f32) {
        let mut i = 0;
        while i < self.alive {
            let p = &mut self.pool[i];
            p.life -= dt;
            if p.life <= 0.0 {
                self.pool.swap(i, self.alive - 1);
                self.alive -= 1;
                continue;
            }
            p.vel.y += p.gravity * dt;
            p.vel *= 1.0 / (1.0 + p.drag * dt);
            p.pos += p.vel * dt;
            if p.pos.y > p.ground_y {
                p.pos.y = p.ground_y;
                p.vel.y *= -0.25;
                p.vel.x *= 0.6;
            }
            p.rot += p.spin * dt;
            p.size += p.grow * dt;
            i += 1;
        }
    }

    pub fn draw(&self, assets: &Assets, front: bool) {
        let Some(atlas) = assets.atlas("fx") else {
            return;
        };
        for p in &self.pool[..self.alive] {
            if p.front != front {
                continue;
            }
            let Some(f) = atlas.frames.get(p.sprite) else {
                continue;
            };
            let t = (p.life / p.max_life).clamp(0.0, 1.0);
            let a = (t * 3.0).min(1.0);
            let c = Color::new(p.color.r, p.color.g, p.color.b, p.color.a * a);
            draw_frame(
                &atlas.texture,
                f,
                p.pos,
                &Sprite {
                    scale: p.size.max(0.01),
                    rot: p.rot,
                    color: c,
                    ..Default::default()
                },
            );
        }
    }

    // ------------------------------------------------------------ presets

    pub fn snow_burst(&mut self, pos: Vec2, n: usize, power: f32, ground: f32) {
        for _ in 0..self.n(n) {
            let a = rand::gen_range(-3.0f32, 0.1);
            let s = rand::gen_range(0.3, 1.0) * power;
            self.spawn(Particle {
                pos: pos + vec2(rand::gen_range(-8.0, 8.0), rand::gen_range(-8.0, 8.0)),
                vel: vec2(a.cos(), a.sin()) * s,
                life: rand::gen_range(0.4, 0.9),
                max_life: 0.9,
                sprite: if rand::gen_range(0, 3) == 0 {
                    "clump"
                } else {
                    "flake"
                },
                size: rand::gen_range(0.25, 0.6),
                grow: -0.2,
                spin: rand::gen_range(-6.0, 6.0),
                gravity: 900.0,
                drag: 1.5,
                ground_y: ground,
                front: true,
                ..Default::default()
            });
        }
    }

    pub fn puff(&mut self, pos: Vec2, size: f32, front: bool) {
        self.spawn(Particle {
            pos,
            vel: vec2(rand::gen_range(-20.0, 20.0), -30.0),
            life: 0.45,
            max_life: 0.45,
            sprite: if rand::gen_range(0, 2) == 0 {
                "puff_a"
            } else {
                "puff_b"
            },
            size: size * 0.6,
            grow: size * 1.2,
            rot: rand::gen_range(-0.3, 0.3),
            front,
            ..Default::default()
        });
    }

    pub fn shards(&mut self, pos: Vec2, n: usize) {
        for _ in 0..self.n(n) {
            let a = rand::gen_range(0.0, std::f32::consts::TAU);
            self.spawn(Particle {
                pos,
                vel: vec2(a.cos(), a.sin() - 0.6) * rand::gen_range(200.0, 520.0),
                life: 0.7,
                max_life: 0.7,
                sprite: "ice_shards",
                size: rand::gen_range(0.18, 0.35),
                rot: a,
                spin: rand::gen_range(-10.0, 10.0),
                gravity: 1100.0,
                front: true,
                ground_y: 640.0,
                ..Default::default()
            });
        }
    }

    pub fn steam(&mut self, pos: Vec2) {
        self.spawn(Particle {
            pos: pos + vec2(rand::gen_range(-20.0, 20.0), 0.0),
            vel: vec2(rand::gen_range(-15.0, 15.0), rand::gen_range(-70.0, -40.0)),
            life: 1.1,
            max_life: 1.1,
            sprite: "steam",
            size: 0.5,
            grow: 0.9,
            color: Color::new(1.0, 1.0, 1.0, 0.55),
            drag: 0.6,
            ..Default::default()
        });
    }

    pub fn drop(&mut self, pos: Vec2, ground: f32) {
        self.spawn(Particle {
            pos,
            vel: vec2(rand::gen_range(-30.0, 30.0), rand::gen_range(-40.0, 10.0)),
            life: 0.8,
            max_life: 0.8,
            sprite: "drop",
            size: rand::gen_range(0.45, 0.7),
            gravity: 1200.0,
            ground_y: ground,
            front: true,
            ..Default::default()
        });
    }

    pub fn flame(&mut self, pos: Vec2) {
        self.spawn(Particle {
            pos,
            vel: vec2(rand::gen_range(-30.0, 30.0), rand::gen_range(-120.0, -60.0)),
            life: 0.35,
            max_life: 0.35,
            sprite: "flame",
            size: rand::gen_range(0.4, 0.7),
            grow: -1.0,
            front: true,
            ..Default::default()
        });
    }

    pub fn sparkle(&mut self, pos: Vec2, color: Color) {
        self.spawn(Particle {
            pos,
            vel: vec2(rand::gen_range(-60.0, 60.0), rand::gen_range(-90.0, -20.0)),
            life: 0.6,
            max_life: 0.6,
            sprite: "snowflake",
            size: rand::gen_range(0.18, 0.32),
            spin: rand::gen_range(-4.0, 4.0),
            color,
            front: true,
            ..Default::default()
        });
    }

    pub fn trail(&mut self, pos: Vec2, vel: Vec2) {
        self.spawn(Particle {
            pos: pos + vec2(rand::gen_range(-6.0, 6.0), rand::gen_range(-4.0, 2.0)),
            vel: vel + vec2(rand::gen_range(-40.0, 40.0), rand::gen_range(-120.0, -40.0)),
            life: 0.5,
            max_life: 0.5,
            sprite: "flake",
            size: rand::gen_range(0.3, 0.6),
            gravity: 500.0,
            drag: 2.0,
            front: false,
            ground_y: pos.y + 4.0,
            ..Default::default()
        });
    }
}

// ---------------------------------------------------------------- blizzard

#[derive(Clone, Copy)]
struct Flake {
    pos: Vec2,
    speed: f32,
    size: f32,
    layer: u8,
    phase: f32,
}

/// Three layers of falling snow: far (behind gameplay), mid and near (front, blurred).
pub struct Blizzard {
    flakes: Vec<Flake>,
    pub intensity: f32,
    pub wind: f32,
    t: f32,
    pub max: usize,
}

impl Blizzard {
    pub fn new(max: usize) -> Blizzard {
        let mut b = Blizzard {
            flakes: Vec::with_capacity(max),
            intensity: 0.4,
            wind: -40.0,
            t: 0.0,
            max,
        };
        b.fill();
        b
    }

    pub fn set_max(&mut self, max: usize) {
        self.max = max;
        self.flakes.truncate(max);
        self.fill();
    }

    fn fill(&mut self) {
        while self.flakes.len() < self.max {
            let layer = match rand::gen_range(0, 10) {
                0..=4 => 0,
                5..=8 => 1,
                _ => 2,
            };
            self.flakes.push(Flake {
                pos: vec2(
                    rand::gen_range(-100.0, 1380.0),
                    rand::gen_range(-40.0, 760.0),
                ),
                speed: rand::gen_range(0.7, 1.3),
                size: rand::gen_range(0.7, 1.3),
                layer,
                phase: rand::gen_range(0.0, 6.28),
            });
        }
    }

    /// Flakes live in screen space with a parallax shift from the camera delta.
    pub fn update(&mut self, dt: f32, cam_dx: f32) {
        self.t += dt;
        let active = (self.max as f32 * (0.25 + 0.75 * self.intensity.clamp(0.0, 1.0))) as usize;
        for (i, f) in self.flakes.iter_mut().enumerate() {
            if i >= active {
                break;
            }
            let depth = [0.45, 0.8, 1.5][f.layer as usize];
            let fall = (45.0 + 110.0 * self.intensity) * depth * f.speed;
            let wind = self.wind * depth * (1.0 + self.intensity);
            f.pos.x += (wind + (self.t * 1.3 + f.phase).sin() * 18.0) * dt - cam_dx * depth;
            f.pos.y += fall * dt;
            if f.pos.y > 740.0 {
                f.pos.y = -20.0;
                f.pos.x = rand::gen_range(-100.0, 1380.0);
            }
            if f.pos.x < -120.0 {
                f.pos.x += 1500.0;
            } else if f.pos.x > 1400.0 {
                f.pos.x -= 1500.0;
            }
        }
    }

    /// Draw one layer in UI (screen) space.
    pub fn draw(&self, assets: &Assets, layer: u8, alpha: f32) {
        let Some((tex, fr)) = assets.frame("fx", "flake") else {
            return;
        };
        let active = (self.max as f32 * (0.25 + 0.75 * self.intensity.clamp(0.0, 1.0))) as usize;
        let (base, a) = match layer {
            0 => (5.0, 0.55),
            1 => (9.0, 0.8),
            _ => (18.0, 0.45),
        };
        let c = Color::new(1.0, 1.0, 1.0, a * alpha);
        for f in self.flakes.iter().take(active) {
            if f.layer != layer {
                continue;
            }
            let s = base * f.size;
            // streak in strong wind
            let stretch = 1.0 + (self.wind.abs() / 200.0) * self.intensity;
            draw_texture_ex(
                tex,
                f.pos.x - s * stretch * 0.5,
                f.pos.y - s * 0.5,
                c,
                DrawTextureParams {
                    dest_size: Some(vec2(s * stretch, s)),
                    source: Some(fr.rect),
                    ..Default::default()
                },
            );
        }
    }
}
