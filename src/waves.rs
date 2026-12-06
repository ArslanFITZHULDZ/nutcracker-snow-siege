//! Siege structure: tutorial → three waves (the third in a great snowstorm)
//! → the Mouse King. Spawn tables are data; wave ends when the field is clear.

use crate::bosses::mouse_king::MouseKing;
use crate::enemies::EnemyKind;
use crate::world::{Obstacle, World};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Tutorial,
    Intro,
    Wave(u8),
    Break(u8),
    BossIntro,
    Boss,
    Done,
}

pub struct WaveDirector {
    pub stage: Stage,
    pub t: f32,
    pub queue: Vec<(f32, EnemyKind)>,
    pub tutorial_step: u8,
    pub tutorial_t: f32,
    pub total_time: f32,
}

/// (time, kind) spawn table for each wave.
pub fn wave_table(n: u8) -> Vec<(f32, EnemyKind)> {
    use EnemyKind::*;
    let mut v: Vec<(f32, EnemyKind)> = match n {
        1 => vec![
            (1.5, Runner),
            (5.0, Runner),
            (8.0, Runner),
            (11.0, Swordsman),
            (13.0, Runner),
            (16.0, Runner),
            (19.0, Runner),
            (21.0, Swordsman),
            (25.0, Runner),
            (27.0, Runner),
            (31.0, Swordsman),
            (34.0, Runner),
        ],
        2 => vec![
            (1.0, Runner),
            (3.0, Firebug),
            (6.0, Runner),
            (9.0, Swordsman),
            (12.0, Runner),
            (14.0, Firebug),
            (17.0, Musketeer),
            (20.0, Runner),
            (22.0, Swordsman),
            (25.0, Firebug),
            (27.0, Runner),
            (30.0, Musketeer),
            (32.0, Swordsman),
            (35.0, Runner),
            (37.0, Firebug),
            (40.0, Runner),
        ],
        _ => vec![
            (1.0, Runner),
            (2.5, Runner),
            (4.0, Cannoneer),
            (7.0, Swordsman),
            (9.0, Firebug),
            (11.0, Runner),
            (13.0, Heavy),
            (15.0, Musketeer),
            (17.0, Runner),
            (19.0, Swordsman),
            (21.0, Firebug),
            (23.0, Runner),
            (25.0, Cannoneer),
            (27.0, Swordsman),
            (29.0, Musketeer),
            (31.0, Heavy),
            (33.0, Runner),
            (35.0, Firebug),
            (37.0, Runner),
            (39.0, Swordsman),
            (42.0, Runner),
        ],
    };
    v.reverse();
    v
}

impl WaveDirector {
    pub fn new(tutorial: bool) -> WaveDirector {
        WaveDirector {
            stage: if tutorial {
                Stage::Tutorial
            } else {
                Stage::Intro
            },
            t: 0.0,
            queue: Vec::new(),
            tutorial_step: 0,
            tutorial_t: 0.0,
            total_time: 0.0,
        }
    }

    pub fn wave_number(&self) -> u8 {
        match self.stage {
            Stage::Wave(n) => n,
            Stage::Break(n) => n.saturating_sub(1).max(1),
            Stage::BossIntro | Stage::Boss | Stage::Done => 4,
            _ => 0,
        }
    }
}

impl World {
    pub fn update_waves(&mut self, dt: f32) {
        if self.outcome.is_some() {
            return;
        }
        self.waves.t += dt;
        self.waves.total_time += dt;
        let spawn_x = self.bal.world.spawn_x;
        match self.waves.stage {
            Stage::Tutorial => {
                self.update_tutorial(dt);
            }
            Stage::Intro => {
                if self.waves.t > 0.01 && self.waves.t - dt <= 0.01 {
                    self.banner("let_it_snow", "", 2.6, true);
                    self.sound("fanfare", 0.8);
                }
                if self.waves.t > 2.6 {
                    self.start_wave(1);
                }
            }
            Stage::Wave(n) => {
                while let Some(&(at, kind)) = self.waves.queue.last() {
                    if self.waves.t >= at {
                        self.waves.queue.pop();
                        let jitter = macroquad::rand::gen_range(0.0, 60.0);
                        self.spawn_enemy(kind, spawn_x + jitter);
                        if kind == EnemyKind::Firebug {
                            self.hint("hint_melt");
                        }
                    } else {
                        break;
                    }
                }
                if self.ult.charge >= 100.0 {
                    self.hint("hint_ult");
                }
                if self.waves.queue.is_empty() && self.active_enemies() == 0 {
                    self.waves.stage = Stage::Break(n + 1);
                    self.waves.t = 0.0;
                    self.sound("fanfare", 0.5);
                }
            }
            Stage::Break(next) => {
                if self.waves.t > 6.0 {
                    if next >= 4 {
                        self.waves.stage = Stage::BossIntro;
                        self.waves.t = 0.0;
                        self.storm_target = 0.75;
                        self.banner("boss_banner", "", 3.5, true);
                        self.sound("roar", 1.0);
                        self.cam.add_trauma(0.5);
                        let king = MouseKing::new(
                            &self.bal,
                            &self.clips,
                            self.bal.world.width + 120.0,
                            self.ground(),
                        );
                        self.boss = Some(king);
                    } else {
                        self.start_wave(next);
                    }
                }
            }
            Stage::BossIntro => {
                if self.waves.t > 3.0 {
                    self.waves.stage = Stage::Boss;
                    self.waves.t = 0.0;
                }
            }
            Stage::Boss => {
                if self.boss.as_ref().map(|b| b.defeated()).unwrap_or(true) {
                    self.waves.stage = Stage::Done;
                    self.outcome = Some(crate::world::Outcome::Victory);
                    self.outcome_t = 0.0;
                    // remaining mice flee in panic
                    for i in 0..self.enemies.len() {
                        let dir = 1.0;
                        self.damage_enemy(i, 999.0, dir, 300.0, true);
                    }
                    self.hazards.clear();
                    self.sound("fanfare", 1.0);
                }
            }
            Stage::Done => {}
        }
    }

    pub fn start_wave(&mut self, n: u8) {
        self.waves.stage = Stage::Wave(n);
        self.waves.t = 0.0;
        self.waves.queue = wave_table(n);
        self.banner("wave_banner", &n.to_string(), 2.4, true);
        self.sound("fanfare", 0.6);
        match n {
            2 => {
                self.storm_target = 0.5;
                for x in [1880.0, 2330.0] {
                    self.obstacles.push(Obstacle {
                        x,
                        hp: 4.0,
                        alive: true,
                        shake: 0.0,
                    });
                }
            }
            3 => {
                self.storm_target = 1.0;
                self.banner("storm_banner", "", 3.0, true);
                self.hint("hint_storm");
                self.obstacles.push(Obstacle {
                    x: 2100.0,
                    hp: 5.0,
                    alive: true,
                    shake: 0.0,
                });
            }
            _ => {
                self.storm_target = 0.35;
            }
        }
    }
}
