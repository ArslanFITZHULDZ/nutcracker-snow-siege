//! Asset registry: texture atlases, standalone textures, fonts and sounds.
//!
//! Loading is staged (menu → gameplay → enemies/forts → boss → extra audio)
//! and runs in a macroquad coroutine so menus keep animating while the rest
//! of the game streams in. Every texture is loaded exactly once and shared.

use macroquad::audio::{load_sound, Sound};
use macroquad::experimental::coroutines::{start_coroutine, Coroutine};
use macroquad::prelude::*;
use nanoserde::DeJson;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub rect: Rect,
    pub pivot: Vec2,
    pub scale: f32,
}

#[derive(DeJson)]
struct AtlasJson {
    image: String,
    w: u32,
    h: u32,
    #[nserde(default)]
    format: String,
    frames: HashMap<String, Vec<f32>>,
}

pub struct Atlas {
    pub texture: Texture2D,
    pub frames: HashMap<String, Frame>,
}

pub fn parse_atlas_frames(src: &str) -> Result<(String, HashMap<String, Frame>), String> {
    let j = AtlasJson::deserialize_json(src).map_err(|e| e.to_string())?;
    let _ = (j.w, j.h, &j.format);
    let mut frames = HashMap::new();
    for (k, v) in j.frames {
        if v.len() < 6 {
            return Err(format!("frame {k} malformed"));
        }
        frames.insert(
            k,
            Frame {
                rect: Rect::new(v[0], v[1], v[2], v[3]),
                pivot: vec2(v[4], v[5]),
                scale: *v.get(6).unwrap_or(&1.0),
            },
        );
    }
    Ok((j.image, frames))
}

impl Atlas {
    pub fn frame(&self, name: &str) -> Option<&Frame> {
        self.frames.get(name)
    }
}

/// (atlas name, folder) — each atlas is `assets/<folder>/<name>.png|json`.
pub const ATLASES: &[(&str, &str, u8)] = &[
    ("ui", "ui", 1),
    ("hero", "characters", 1),
    ("hero_extra", "characters", 1),
    ("guests", "characters", 1),
    ("snow", "snow", 1),
    ("fx", "effects", 2),
    ("ultimate", "ultimate", 2),
    ("mice", "enemies", 3),
    ("king", "bosses", 4),
    ("env_anim", "environment", 1),
];

pub const TEXTURES: &[(&str, u8)] = &[
    ("ui/difficulty_cozy.png", 1),
    ("ui/difficulty_classic.png", 1),
    ("ui/difficulty_challenge.png", 1),
    ("environment/bg_far.png", 1),
    ("environment/hills.png", 1),
    ("environment/houses.png", 1),
    ("environment/ground.png", 1),
    ("environment/castle.png", 1),
    ("environment/lamp.png", 1),
    ("environment/flag.png", 1),
    ("environment/foreground.png", 2),
    ("environment/ice.png", 2),
];

/// (key, file, stage)
pub const SOUNDS: &[(&str, &str, u8)] = &[
    ("music_menu", "audio/music_menu.wav", 1),
    ("click", "audio/click.wav", 1),
    ("music_battle", "audio/music_battle.wav", 2),
    ("shoot", "audio/shoot.wav", 2),
    ("hit", "audio/hit.wav", 2),
    ("crunch", "audio/crunch.wav", 2),
    ("step", "audio/step.wav", 2),
    ("jump", "audio/jump.wav", 2),
    ("land", "audio/land.wav", 2),
    ("slash", "audio/slash.wav", 2),
    ("collect", "audio/collect.wav", 2),
    ("build", "audio/build.wav", 2),
    ("break", "audio/break.wav", 3),
    ("slide", "audio/slide.wav", 2),
    ("roll", "audio/roll.wav", 2),
    ("freeze", "audio/freeze.wav", 2),
    ("hurt", "audio/hurt.wav", 2),
    ("squeak", "audio/squeak.wav", 3),
    ("laugh", "audio/laugh.wav", 3),
    ("fire", "audio/fire.wav", 3),
    ("cannon", "audio/cannon.wav", 3),
    ("melt", "audio/melt.wav", 3),
    ("wind", "audio/wind.wav", 2),
    ("ult_charge", "audio/ult_charge.wav", 2),
    ("ult_boom", "audio/ult_boom.wav", 2),
    ("fanfare", "audio/fanfare.wav", 2),
    ("music_boss", "audio/music_boss.wav", 4),
    ("roar", "audio/roar.wav", 4),
    ("music_victory", "audio/music_victory.wav", 5),
    ("music_defeat", "audio/music_defeat.wav", 5),
];

pub const FONT_TITLE: &str = "fonts/Lobster-Regular.ttf";
pub const FONT_BODY: &str = "fonts/NotoSerifDisplay-Bold.ttf";

pub struct Assets {
    pub atlases: HashMap<String, Atlas>,
    pub textures: HashMap<String, Texture2D>,
    pub sounds: HashMap<String, Sound>,
    pub title_font: Option<Font>,
    pub body_font: Option<Font>,
    pub missing: Vec<String>,
}

impl Assets {
    pub fn new() -> Assets {
        Assets {
            atlases: HashMap::new(),
            textures: HashMap::new(),
            sounds: HashMap::new(),
            title_font: None,
            body_font: None,
            missing: Vec::new(),
        }
    }

    pub fn atlas(&self, name: &str) -> Option<&Atlas> {
        self.atlases.get(name)
    }

    pub fn frame(&self, atlas: &str, frame: &str) -> Option<(&Texture2D, Frame)> {
        let a = self.atlases.get(atlas)?;
        let f = a.frames.get(frame)?;
        Some((&a.texture, *f))
    }

    pub fn tex(&self, name: &str) -> Option<&Texture2D> {
        self.textures.get(name)
    }

    pub fn has_stage(&self, stage: u8) -> bool {
        ATLASES
            .iter()
            .filter(|a| a.2 <= stage)
            .all(|a| self.atlases.contains_key(a.0))
            && TEXTURES
                .iter()
                .filter(|t| t.1 <= stage)
                .all(|t| self.textures.contains_key(t.0) || self.missing.iter().any(|m| m == t.0))
    }
}

impl Default for Assets {
    fn default() -> Self {
        Self::new()
    }
}

enum Job {
    Atlas(&'static str, &'static str),
    Texture(&'static str),
    Sound(&'static str, &'static str),
}

enum Loaded {
    Atlas(String, Option<(Texture2D, HashMap<String, Frame>)>),
    Texture(String, Option<Texture2D>),
    Sound(String, Option<Sound>),
}

/// Background loader. Jobs are ordered by stage; one coroutine at a time.
pub struct Loader {
    jobs: Vec<(Job, u8)>,
    current: Option<Coroutine<Loaded>>,
    pub total: usize,
    pub done: usize,
    pub done_stage: u8,
    next_stage_in_flight: u8,
}

impl Loader {
    pub fn new(max_stage: u8) -> Loader {
        let mut jobs: Vec<(Job, u8)> = Vec::new();
        // the loading card's backdrop goes first (jobs keep their order per stage)
        let first = "environment/bg_far.png";
        if TEXTURES.iter().any(|t| t.0 == first && t.1 <= max_stage) {
            jobs.push((Job::Texture(first), 0));
        }
        for (n, f, s) in ATLASES {
            if *s <= max_stage {
                jobs.push((Job::Atlas(n, f), *s));
            }
        }
        for (t, s) in TEXTURES {
            if *s <= max_stage && *t != first {
                jobs.push((Job::Texture(t), *s));
            }
        }
        for (k, f, s) in SOUNDS {
            if *s <= max_stage {
                jobs.push((Job::Sound(k, f), *s));
            }
        }
        jobs.sort_by_key(|j| j.1);
        jobs.reverse(); // pop from the end
        let total = jobs.len();
        Loader {
            jobs,
            current: None,
            total,
            done: 0,
            done_stage: 0,
            next_stage_in_flight: 0,
        }
    }

    pub fn progress(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            self.done as f32 / self.total as f32
        }
    }

    pub fn finished(&self) -> bool {
        self.jobs.is_empty() && self.current.is_none()
    }

    /// Stage fully loaded (all jobs with stage <= s are done)?
    pub fn stage_ready(&self, s: u8) -> bool {
        !self.jobs.iter().any(|j| j.1 <= s)
            && (self.current.is_none() || self.next_stage_in_flight > s)
    }

    /// Poll once per frame.
    pub fn poll(&mut self, assets: &mut Assets) {
        if let Some(c) = &self.current {
            if !c.is_done() {
                return;
            }
            if let Some(l) = c.retrieve() {
                self.done += 1;
                match l {
                    Loaded::Atlas(n, Some((t, f))) => {
                        assets.atlases.insert(
                            n,
                            Atlas {
                                texture: t,
                                frames: f,
                            },
                        );
                    }
                    Loaded::Texture(n, Some(t)) => {
                        assets.textures.insert(n, t);
                    }
                    Loaded::Sound(n, Some(s)) => {
                        assets.sounds.insert(n, s);
                    }
                    Loaded::Atlas(n, None) | Loaded::Texture(n, None) | Loaded::Sound(n, None) => {
                        warn!("missing asset {}", n);
                        assets.missing.push(n);
                    }
                }
            }
            self.current = None;
        }
        if let Some((job, stage)) = self.jobs.pop() {
            self.next_stage_in_flight = stage;
            self.current = Some(match job {
                Job::Atlas(name, folder) => start_coroutine(async move {
                    let json = load_string(&format!("assets/{folder}/{name}.json"))
                        .await
                        .ok();
                    let parsed = json.and_then(|j| parse_atlas_frames(&j).ok());
                    match parsed {
                        Some((image, frames)) => {
                            match load_texture(&format!("assets/{folder}/{image}")).await {
                                Ok(t) => {
                                    t.set_filter(FilterMode::Linear);
                                    Loaded::Atlas(name.to_string(), Some((t, frames)))
                                }
                                Err(_) => Loaded::Atlas(name.to_string(), None),
                            }
                        }
                        None => Loaded::Atlas(name.to_string(), None),
                    }
                }),
                Job::Texture(path) => start_coroutine(async move {
                    let t = load_texture(&format!("assets/{path}")).await.ok();
                    if let Some(t) = &t {
                        t.set_filter(FilterMode::Linear);
                    }
                    Loaded::Texture(path.to_string(), t)
                }),
                Job::Sound(key, path) => start_coroutine(async move {
                    let s = load_sound(&format!("assets/{path}")).await.ok();
                    Loaded::Sound(key.to_string(), s)
                }),
            });
        } else {
            self.done_stage = 255;
        }
    }
}
