//! Side-scrolling camera: smoothed follow with look-ahead, soft zoom,
//! trauma-based shake and hit-stop.

use macroquad::prelude::*;

pub struct GameCamera {
    pub center: Vec2,
    pub zoom: f32,
    pub zoom_target: f32,
    pub trauma: f32,
    pub shake: Vec2,
    pub rot: f32,
    pub hitstop: f32,
    pub effects: f32,
    pub world_w: f32,
    t: f32,
    pub focus_override: Option<Vec2>,
    /// multiplier from framing several heroes (≤ 1 zooms out)
    pub group_zoom: f32,
}

impl GameCamera {
    pub fn new(world_w: f32) -> GameCamera {
        GameCamera {
            center: vec2(640.0, 360.0),
            zoom: 1.0,
            zoom_target: 1.0,
            trauma: 0.0,
            shake: Vec2::ZERO,
            rot: 0.0,
            hitstop: 0.0,
            effects: 1.0,
            world_w,
            t: 0.0,
            focus_override: None,
            group_zoom: 1.0,
        }
    }

    pub fn add_trauma(&mut self, amount: f32) {
        self.trauma = (self.trauma + amount * self.effects).min(1.0);
    }

    pub fn hit_stop(&mut self, secs: f32) {
        self.hitstop = self.hitstop.max(secs * self.effects.max(0.3));
    }

    /// `player` world position, `facing` ±1, `vx` horizontal velocity.
    pub fn update(&mut self, player: Vec2, facing: f32, vx: f32, dt: f32) {
        self.t += dt;
        let look = facing * 140.0 + vx * 0.25;
        // keep the ground line at the same height on screen when zoomed out
        let base_y = 600.0 - 240.0 / self.zoom.max(0.1);
        let mut target = vec2(player.x + look, base_y + (player.y - 520.0).min(0.0) * 0.35);
        if let Some(f) = self.focus_override {
            target = f;
        }
        let half_w = 640.0 / self.zoom;
        target.x = target.x.clamp(half_w, self.world_w - half_w);
        let k = 1.0 - (-dt * 4.5).exp();
        self.center += (target - self.center) * k;
        self.center.x = self.center.x.clamp(half_w, self.world_w - half_w);
        let kz = 1.0 - (-dt * 3.0).exp();
        self.zoom += (self.zoom_target * self.group_zoom - self.zoom) * kz;
        // shake
        self.trauma = (self.trauma - dt * 1.4).max(0.0);
        let s = self.trauma * self.trauma;
        let n = |o: f32| (self.t * 37.0 + o).sin() * 0.6 + (self.t * 59.0 + o * 1.7).sin() * 0.4;
        self.shake = vec2(n(1.0), n(7.0)) * 26.0 * s;
        self.rot = n(13.0) * 0.025 * s;
    }

    pub fn view_center(&self) -> Vec2 {
        self.center + self.shake
    }

    pub fn left(&self) -> f32 {
        self.center.x - 640.0 / self.zoom
    }
    pub fn right(&self) -> f32 {
        self.center.x + 640.0 / self.zoom
    }
}
