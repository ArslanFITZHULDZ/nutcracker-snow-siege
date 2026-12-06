//! Music with cross-fades between tracks and rate-limited sound effects.
//! Browsers only allow audio after the first user gesture; quad-snd resumes
//! the AudioContext on the first click / key / touch, and music is only
//! started after the title screen has been dismissed.

use crate::assets::Assets;
use macroquad::audio::{play_sound, set_sound_volume, stop_sound, PlaySoundParams};
use std::collections::HashMap;

pub struct Audio {
    pub music_volume: f32,
    pub sfx_volume: f32,
    current: Option<String>,
    fading_out: Vec<(String, f32)>,
    fade_in: f32,
    last_played: HashMap<String, f64>,
    time: f64,
    pub unlocked: bool,
    loops: HashMap<String, f32>,
    duck: f32,
}

impl Audio {
    pub fn new(music: f32, sfx: f32) -> Audio {
        Audio {
            music_volume: music,
            sfx_volume: sfx,
            current: None,
            fading_out: Vec::new(),
            fade_in: 1.0,
            last_played: HashMap::new(),
            time: 0.0,
            unlocked: false,
            loops: HashMap::new(),
            duck: 1.0,
        }
    }

    pub fn play_music(&mut self, assets: &Assets, key: &str) {
        if !self.unlocked || self.current.as_deref() == Some(key) {
            return;
        }
        let Some(snd) = assets.sounds.get(key) else {
            return;
        };
        if let Some(old) = self.current.take() {
            self.fading_out.push((old, 1.0));
        }
        self.fading_out.retain(|(k, _)| k != key);
        stop_sound(snd);
        play_sound(
            snd,
            PlaySoundParams {
                looped: !key.ends_with("defeat") && !key.ends_with("victory"),
                volume: 0.0,
            },
        );
        self.current = Some(key.to_string());
        self.fade_in = 0.0;
    }

    pub fn current_music(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn stop_music(&mut self, assets: &Assets) {
        if let Some(old) = self.current.take() {
            if let Some(s) = assets.sounds.get(&old) {
                stop_sound(s);
            }
        }
    }

    /// Lower the music under big moments (ultimate, boss roar).
    pub fn duck(&mut self, amount: f32) {
        self.duck = amount;
    }

    pub fn update(&mut self, assets: &Assets, dt: f32) {
        self.time += dt as f64;
        self.duck = (self.duck + dt * 0.8).min(1.0);
        if let Some(cur) = &self.current {
            self.fade_in = (self.fade_in + dt / 1.2).min(1.0);
            if let Some(s) = assets.sounds.get(cur) {
                set_sound_volume(s, self.music_volume * self.fade_in * 0.8 * self.duck);
            }
        }
        for (k, v) in self.fading_out.iter_mut() {
            *v -= dt / 1.0;
            if let Some(s) = assets.sounds.get(k) {
                if *v <= 0.0 {
                    stop_sound(s);
                } else {
                    set_sound_volume(s, self.music_volume * *v * 0.8);
                }
            }
        }
        self.fading_out.retain(|(_, v)| *v > 0.0);
    }

    /// Fire-and-forget effect. `gap` suppresses rapid repeats of the same key.
    pub fn sfx(&mut self, assets: &Assets, key: &str, volume: f32) {
        self.sfx_gap(assets, key, volume, 0.045);
    }

    pub fn sfx_gap(&mut self, assets: &Assets, key: &str, volume: f32, gap: f64) {
        if !self.unlocked || self.sfx_volume <= 0.0 {
            return;
        }
        let last = self.last_played.get(key).copied().unwrap_or(-10.0);
        if self.time - last < gap {
            return;
        }
        if let Some(s) = assets.sounds.get(key) {
            play_sound(
                s,
                PlaySoundParams {
                    looped: false,
                    volume: (volume * self.sfx_volume).min(1.0),
                },
            );
            self.last_played.insert(key.to_string(), self.time);
        }
    }

    /// Looping ambience whose volume is driven every frame (wind, sliding).
    pub fn set_loop(&mut self, assets: &Assets, key: &str, volume: f32) {
        if !self.unlocked {
            return;
        }
        let Some(s) = assets.sounds.get(key) else {
            return;
        };
        let v = (volume * self.sfx_volume).clamp(0.0, 1.0);
        match self.loops.get(key) {
            None => {
                if v > 0.01 {
                    play_sound(
                        s,
                        PlaySoundParams {
                            looped: true,
                            volume: v,
                        },
                    );
                    self.loops.insert(key.to_string(), v);
                }
            }
            Some(_) => {
                set_sound_volume(s, v);
                self.loops.insert(key.to_string(), v);
            }
        }
    }

    pub fn stop_loops(&mut self, assets: &Assets) {
        for k in self.loops.keys() {
            if let Some(s) = assets.sounds.get(k) {
                stop_sound(s);
            }
        }
        self.loops.clear();
    }
}
