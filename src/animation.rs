//! Universal animation controller.
//!
//! * clips come from `config/animations.json` and reference named frames of a
//!   texture atlas (individual PNG frames were packed by `scripts/optimize_assets.py`)
//! * looped / one-shot clips, per-frame events, state priorities
//! * smooth cross-fade between states, flipping, pivots, scale, rotation,
//!   squash & stretch and strip-based procedural deformation (see `rendering.rs`)

use nanoserde::DeJson;
use std::collections::HashMap;

#[derive(DeJson, Clone, Debug)]
pub struct EventDef {
    pub frame: usize,
    pub name: String,
}

#[derive(DeJson, Clone, Debug)]
pub struct ClipDef {
    pub atlas: String,
    pub frames: Vec<String>,
    pub fps: f32,
    pub looped: bool,
    #[nserde(default)]
    pub priority: i32,
    #[nserde(default)]
    pub events: Vec<EventDef>,
}

#[derive(DeJson, Clone, Debug)]
pub struct ClipFile {
    pub clips: HashMap<String, ClipDef>,
}

pub const DEFAULT_CLIPS: &str = include_str!("../config/animations.json");

pub struct ClipLibrary {
    pub clips: HashMap<String, ClipDef>,
}

impl ClipLibrary {
    pub fn parse(src: &str) -> Result<ClipLibrary, String> {
        let f = ClipFile::deserialize_json(src).map_err(|e| format!("animations.json: {e}"))?;
        for (name, c) in &f.clips {
            if c.frames.is_empty() {
                return Err(format!("clip {name} has no frames"));
            }
            if c.fps <= 0.0 {
                return Err(format!("clip {name} has invalid fps"));
            }
            for e in &c.events {
                if e.frame >= c.frames.len() {
                    return Err(format!(
                        "clip {name}: event {} on missing frame {}",
                        e.name, e.frame
                    ));
                }
            }
        }
        Ok(ClipLibrary { clips: f.clips })
    }

    pub fn load_default() -> ClipLibrary {
        ClipLibrary::parse(DEFAULT_CLIPS).expect("embedded animations.json must parse")
    }

    pub fn get(&self, name: &str) -> Option<&ClipDef> {
        self.clips.get(name)
    }

    pub fn duration(&self, name: &str) -> f32 {
        self.get(name)
            .map(|c| c.frames.len() as f32 / c.fps)
            .unwrap_or(0.0)
    }
}

/// Runtime state of one animated object.
#[derive(Clone, Debug)]
pub struct Animator {
    pub clip: String,
    pub time: f32,
    pub frame: usize,
    pub finished: bool,
    pub priority: i32,
    pub speed: f32,
    /// previous clip/frame for cross-fade
    pub prev: Option<(String, usize)>,
    pub blend: f32,
    pub blend_time: f32,
    events: Vec<String>,
}

impl Animator {
    pub fn new(clip: &str) -> Animator {
        Animator {
            clip: clip.to_string(),
            time: 0.0,
            frame: 0,
            finished: false,
            priority: 0,
            speed: 1.0,
            prev: None,
            blend: 0.0,
            blend_time: 0.07,
            events: Vec::new(),
        }
    }

    /// Request a clip. Lower priority requests are ignored while a higher
    /// priority one-shot clip is still playing. Returns true if switched.
    pub fn play(&mut self, lib: &ClipLibrary, clip: &str) -> bool {
        self.play_ex(lib, clip, false)
    }

    pub fn play_ex(&mut self, lib: &ClipLibrary, clip: &str, restart: bool) -> bool {
        let Some(def) = lib.get(clip) else {
            return false;
        };
        if self.clip == clip && !restart {
            return false;
        }
        let cur_locked = lib
            .get(&self.clip)
            .map(|c| !c.looped && !self.finished)
            .unwrap_or(false);
        if cur_locked && def.priority < self.priority {
            return false;
        }
        self.force(lib, clip);
        true
    }

    /// Switch regardless of priority.
    pub fn force(&mut self, lib: &ClipLibrary, clip: &str) {
        let Some(def) = lib.get(clip) else { return };
        if self.clip != clip {
            self.prev = Some((self.clip.clone(), self.frame));
            self.blend = self.blend_time;
        }
        self.clip = clip.to_string();
        self.time = 0.0;
        self.frame = 0;
        self.finished = false;
        self.priority = def.priority;
        // events on frame 0 fire immediately
        for e in &def.events {
            if e.frame == 0 {
                self.events.push(e.name.clone());
            }
        }
    }

    /// Advance time; returns the events crossed this step.
    pub fn update(&mut self, lib: &ClipLibrary, dt: f32) -> Vec<String> {
        let mut out = std::mem::take(&mut self.events);
        if self.blend > 0.0 {
            self.blend = (self.blend - dt).max(0.0);
            if self.blend == 0.0 {
                self.prev = None;
            }
        }
        let Some(def) = lib.get(&self.clip) else {
            return out;
        };
        if self.finished {
            return out;
        }
        let old_raw = (self.time * def.fps) as usize;
        self.time += dt * self.speed;
        let n = def.frames.len();
        let raw = (self.time * def.fps) as usize;
        let new_frame = if def.looped { raw % n } else { raw.min(n - 1) };
        if !def.looped && raw >= n {
            self.finished = true;
            self.priority = 0;
        }
        if raw > old_raw {
            // Count elapsed frames, not just the difference between wrapped indices.
            // A slow frame can cross a whole loop or reach the final one-shot event.
            let end = if def.looped { raw.min(old_raw.saturating_add(256)) } else { raw.min(n - 1) };
            for index in old_raw.saturating_add(1)..=end {
                let f = if def.looped { index % n } else { index };
                for e in &def.events {
                    if e.frame == f {
                        out.push(e.name.clone());
                    }
                }
            }
        }
        self.frame = new_frame;
        out
    }

    pub fn frame_name<'a>(&self, lib: &'a ClipLibrary) -> Option<(&'a str, &'a str)> {
        let def = lib.get(&self.clip)?;
        Some((
            def.atlas.as_str(),
            def.frames[self.frame.min(def.frames.len() - 1)].as_str(),
        ))
    }

    pub fn prev_frame_name<'a>(&self, lib: &'a ClipLibrary) -> Option<(&'a str, &'a str, f32)> {
        let (clip, frame) = self.prev.as_ref()?;
        let def = lib.get(clip)?;
        let alpha = if self.blend_time > 0.0 {
            self.blend / self.blend_time
        } else {
            0.0
        };
        Some((
            def.atlas.as_str(),
            def.frames[(*frame).min(def.frames.len() - 1)].as_str(),
            alpha,
        ))
    }

    /// 0..1 progress through a one-shot clip.
    pub fn progress(&self, lib: &ClipLibrary) -> f32 {
        let d = lib.duration(&self.clip);
        if d <= 0.0 {
            1.0
        } else {
            (self.time * self.speed / d).min(1.0)
        }
    }
}

/// Critically-damped spring used for secondary motion (hats, feathers, capes).
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub pos: f32,
    pub vel: f32,
}

impl Spring {
    pub fn update(&mut self, target: f32, stiffness: f32, damping: f32, dt: f32) {
        let force = (target - self.pos) * stiffness - self.vel * damping;
        self.vel += force * dt;
        self.pos += self.vel * dt;
    }
}

/// Squash & stretch helper: decays an impulse back to (1,1) with overshoot.
#[derive(Clone, Copy, Debug)]
pub struct Squash {
    spring: Spring,
}

impl Default for Squash {
    fn default() -> Self {
        Squash {
            spring: Spring { pos: 0.0, vel: 0.0 },
        }
    }
}

impl Squash {
    /// positive = stretch tall, negative = squash wide
    pub fn kick(&mut self, amount: f32) {
        self.spring.pos = amount;
        self.spring.vel = 0.0;
    }
    pub fn update(&mut self, dt: f32) {
        self.spring.update(0.0, 320.0, 16.0, dt);
    }
    pub fn scale(&self) -> (f32, f32) {
        let s = self.spring.pos.clamp(-0.45, 0.45);
        (1.0 - s * 0.6, 1.0 + s)
    }
}
