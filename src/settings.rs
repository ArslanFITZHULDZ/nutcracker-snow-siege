//! Settings and records persisted in browser localStorage (files natively).

use crate::localization::Lang;
use crate::platform;
use nanoserde::{DeJson, SerJson};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Low,
    Medium,
    High,
    Auto,
}

/// Match difficulty. The saved integer defaults to the relaxed mode for new players.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Cozy,
    Classic,
    Challenge,
}

impl Difficulty {
    pub fn from_i(i: u8) -> Self {
        match i {
            1 => Self::Classic,
            2 => Self::Challenge,
            _ => Self::Cozy,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Cozy => "diff_cozy",
            Self::Classic => "diff_classic",
            Self::Challenge => "diff_challenge",
        }
    }
}

/// Who plays: one hero, a hero with a computer partner, or two people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameMode {
    Solo,
    WithAi,
    Duo,
}

impl GameMode {
    pub fn from_i(i: u8) -> Self {
        match i {
            1 => Self::WithAi,
            2 => Self::Duo,
            _ => Self::Solo,
        }
    }
    pub fn to_i(self) -> u8 {
        self as u8
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Solo => "mode_solo",
            Self::WithAi => "mode_ai",
            Self::Duo => "mode_duo",
        }
    }
    pub fn players(self) -> usize {
        if self == Self::Solo {
            1
        } else {
            2
        }
    }
}

/// Playable characters (index into the hero list).
pub const CHARACTER_COUNT: u8 = 4;

pub fn character_key(c: u8) -> &'static str {
    match c {
        1 => "char_santa",
        2 => "char_marie",
        3 => "char_cadet",
        _ => "char_hero",
    }
}

impl Quality {
    pub fn from_i(i: u8) -> Quality {
        match i {
            0 => Quality::Low,
            1 => Quality::Medium,
            2 => Quality::High,
            _ => Quality::Auto,
        }
    }
    pub fn to_i(self) -> u8 {
        self as u8
    }
    pub fn key(self) -> &'static str {
        match self {
            Quality::Low => "q_low",
            Quality::Medium => "q_medium",
            Quality::High => "q_high",
            Quality::Auto => "q_auto",
        }
    }
}

#[derive(DeJson, SerJson, Clone, Debug)]
pub struct Settings {
    pub lang: String,
    pub music: f32,
    pub sfx: f32,
    pub effects: f32,
    pub quality: u8,
    pub touch_size: f32,
    pub touch_opacity: f32,
    pub show_fps: bool,
    #[nserde(default)]
    pub difficulty: u8,
    #[nserde(default)]
    pub character: u8,
    #[nserde(default)]
    pub tutorial_seen: bool,
    /// 0 solo, 1 player + computer, 2 two players
    #[nserde(default)]
    pub mode: u8,
    /// partner's character + 1; 0 = not chosen yet (defaults to Marie)
    #[nserde(default)]
    pub character2: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            lang: "ru".into(),
            music: 0.7,
            sfx: 0.85,
            effects: 1.0,
            quality: 3,
            touch_size: 1.0,
            touch_opacity: 0.8,
            show_fps: false,
            difficulty: 0,
            character: 0,
            tutorial_seen: false,
            mode: 0,
            character2: 0,
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        platform::storage_get("snow_siege_settings")
            .and_then(|s| Settings::deserialize_json(&s).ok())
            .map(|mut s| {
                s.music = s.music.clamp(0.0, 1.0);
                s.sfx = s.sfx.clamp(0.0, 1.0);
                s.effects = s.effects.clamp(0.0, 1.0);
                s.touch_size = s.touch_size.clamp(0.7, 1.4);
                s.touch_opacity = s.touch_opacity.clamp(0.25, 1.0);
                s.difficulty = s.difficulty.min(2);
                s.character = s.character.min(CHARACTER_COUNT - 1);
                s.mode = s.mode.min(2);
                s.character2 = s.character2.min(CHARACTER_COUNT);
                s
            })
            .unwrap_or_default()
    }
    pub fn save(&self) {
        platform::storage_set("snow_siege_settings", &self.serialize_json());
    }
    pub fn lang(&self) -> Lang {
        Lang::from_code(&self.lang)
    }
    pub fn quality(&self) -> Quality {
        Quality::from_i(self.quality)
    }
    pub fn difficulty(&self) -> Difficulty {
        Difficulty::from_i(self.difficulty)
    }
    pub fn mode(&self) -> GameMode {
        GameMode::from_i(self.mode)
    }
    /// The second hero's character (Marie unless chosen otherwise).
    pub fn partner_character(&self) -> u8 {
        if self.character2 == 0 {
            2
        } else {
            self.character2 - 1
        }
    }
    pub fn set_partner_character(&mut self, c: u8) {
        self.character2 = c % CHARACTER_COUNT + 1;
    }
}

#[derive(DeJson, SerJson, Clone, Debug, Default)]
pub struct Records {
    pub best_time: f32,
    pub best_score: u32,
    pub wins: u32,
    pub runs: u32,
}

impl Records {
    pub fn load() -> Records {
        platform::storage_get("snow_siege_records")
            .and_then(|s| Records::deserialize_json(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        platform::storage_set("snow_siege_records", &self.serialize_json());
    }
    /// Returns true if this run set a new record.
    pub fn submit(&mut self, won: bool, time: f32, score: u32) -> bool {
        self.runs += 1;
        let mut record = false;
        if score > self.best_score {
            self.best_score = score;
            record = true;
        }
        if won {
            self.wins += 1;
            if self.best_time <= 0.0 || time < self.best_time {
                self.best_time = time;
                record = true;
            }
        }
        self.save();
        record
    }
}
