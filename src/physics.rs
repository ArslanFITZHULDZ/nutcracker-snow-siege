//! Fixed-step physics helpers: AABBs, bodies, one-way platforms.

use macroquad::prelude::*;

pub const FIXED_DT: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb {
    pub fn from_feet(feet: Vec2, w: f32, h: f32) -> Aabb {
        Aabb {
            min: vec2(feet.x - w * 0.5, feet.y - h),
            max: vec2(feet.x + w * 0.5, feet.y),
        }
    }
    pub fn from_center(c: Vec2, w: f32, h: f32) -> Aabb {
        Aabb {
            min: c - vec2(w, h) * 0.5,
            max: c + vec2(w, h) * 0.5,
        }
    }
    pub fn overlaps(&self, o: &Aabb) -> bool {
        self.min.x < o.max.x && self.max.x > o.min.x && self.min.y < o.max.y && self.max.y > o.min.y
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }
    pub fn circle_hit(&self, c: Vec2, r: f32) -> bool {
        let q = c.clamp(self.min, self.max);
        q.distance_squared(c) <= r * r
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Platform {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
    pub sprite: &'static str,
    pub alive: bool,
    pub fall: f32,
    pub wobble: f32,
}

impl Platform {
    pub fn new(cx: f32, y: f32, w: f32, sprite: &'static str) -> Platform {
        Platform {
            x0: cx - w * 0.5,
            x1: cx + w * 0.5,
            y,
            sprite,
            alive: true,
            fall: 0.0,
            wobble: 0.0,
        }
    }
    pub fn center_x(&self) -> f32 {
        (self.x0 + self.x1) * 0.5
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// feet centre
    pub pos: Vec2,
    pub vel: Vec2,
    pub w: f32,
    pub h: f32,
    pub on_ground: bool,
    pub platform: Option<usize>,
    pub drop_through: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StepResult {
    pub landed: bool,
    pub impact_speed: f32,
    pub left_ground: bool,
}

impl Body {
    pub fn new(pos: Vec2, w: f32, h: f32) -> Body {
        Body {
            pos,
            vel: Vec2::ZERO,
            w,
            h,
            on_ground: true,
            platform: None,
            drop_through: 0.0,
        }
    }

    pub fn aabb(&self) -> Aabb {
        Aabb::from_feet(self.pos, self.w, self.h)
    }

    /// Integrate one fixed step against the flat ground and one-way platforms.
    pub fn step(
        &mut self,
        dt: f32,
        gravity: f32,
        ground_y: f32,
        min_x: f32,
        max_x: f32,
        platforms: &[Platform],
    ) -> StepResult {
        let mut r = StepResult::default();
        let was_grounded = self.on_ground;
        self.drop_through = (self.drop_through - dt).max(0.0);
        if !self.on_ground {
            self.vel.y += gravity * dt;
            self.vel.y = self.vel.y.min(1800.0);
        }
        let prev_y = self.pos.y;
        self.pos += self.vel * dt;
        self.pos.x = self.pos.x.clamp(min_x, max_x);
        self.on_ground = false;
        self.platform = None;
        // platforms (only when falling and crossing the top surface)
        if self.vel.y >= 0.0 && self.drop_through <= 0.0 {
            for (i, p) in platforms.iter().enumerate() {
                if !p.alive || p.fall > 0.0 {
                    continue;
                }
                if self.pos.x > p.x0
                    && self.pos.x < p.x1
                    && prev_y <= p.y + 1.0
                    && self.pos.y >= p.y
                {
                    r.impact_speed = self.vel.y;
                    self.pos.y = p.y;
                    self.vel.y = 0.0;
                    self.on_ground = true;
                    self.platform = Some(i);
                    break;
                }
            }
        }
        if self.pos.y >= ground_y {
            if !self.on_ground {
                r.impact_speed = self.vel.y;
            }
            self.pos.y = ground_y;
            self.vel.y = self.vel.y.min(0.0);
            self.on_ground = true;
        }
        r.landed = self.on_ground && !was_grounded;
        r.left_ground = was_grounded && !self.on_ground;
        r
    }
}

/// Move `current` towards `target` by at most `max_delta`.
pub fn approach(current: f32, target: f32, max_delta: f32) -> f32 {
    if current < target {
        (current + max_delta).min(target)
    } else {
        (current - max_delta).max(target)
    }
}
