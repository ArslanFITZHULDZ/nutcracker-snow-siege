//! Development helpers for native builds only: an autopilot that plays the
//! game through the normal Input Manager (so tests exercise real code paths)
//! and periodic screenshots. Enabled only through environment variables:
//!
//! * `SNOW_SIEGE_AUTOPLAY=menu|tutorial|battle|boss|boss2|boss3|preview`
//! * `SNOW_SIEGE_SHOTS=<dir>` and `SNOW_SIEGE_SHOT_EVERY=<seconds>`
//! * `SNOW_SIEGE_GOD=1` keeps the hero and castle alive (for long captures)
//! * `SNOW_SIEGE_QUIT_AFTER=<seconds>` exits the process
//! * `SNOW_SIEGE_PLAYERS=solo|ai|duo` picks the game mode before the menu
//! * `SNOW_SIEGE_TOUCH=1` / `SNOW_SIEGE_PHONE=1` emulate a touch screen / small phone
//!
//! The web build never reads any of these.

use crate::input::{Action, Input};
use crate::scenes::Scene;
use crate::world::{BuildKind, World};

pub struct DevTools {
    pub mode: Option<String>,
    shots_dir: Option<String>,
    shot_every: f32,
    shot_t: f32,
    shot_n: u32,
    pub god: bool,
    quit_after: f32,
    t: f32,
    scene_t: f32,
    last_scene: u8,
    bot_t: f32,
    jumped: bool,
    boss_set: bool,
    last_log: String,
    pub timescale: f32,
}

fn env(k: &str) -> Option<String> {
    if cfg!(target_arch = "wasm32") {
        None
    } else {
        std::env::var(k).ok().filter(|v| !v.is_empty())
    }
}

impl DevTools {
    pub fn from_env() -> DevTools {
        DevTools {
            mode: env("SNOW_SIEGE_AUTOPLAY"),
            shots_dir: env("SNOW_SIEGE_SHOTS"),
            shot_every: env("SNOW_SIEGE_SHOT_EVERY")
                .and_then(|v| v.parse().ok())
                .unwrap_or(3.0),
            shot_t: 0.0,
            shot_n: 0,
            god: env("SNOW_SIEGE_GOD").is_some(),
            quit_after: env("SNOW_SIEGE_QUIT_AFTER")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0),
            t: 0.0,
            scene_t: 0.0,
            last_scene: 255,
            bot_t: 0.0,
            jumped: false,
            boss_set: false,
            last_log: String::new(),
            timescale: env("SNOW_SIEGE_TIMESCALE")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0),
        }
    }

    /// Game mode forced from the environment (native only).
    pub fn players_mode() -> Option<u8> {
        match env("SNOW_SIEGE_PLAYERS")?.as_str() {
            "solo" => Some(0),
            "ai" => Some(1),
            "duo" => Some(2),
            _ => None,
        }
    }

    pub fn active(&self) -> bool {
        self.mode.is_some() || self.shots_dir.is_some() || self.quit_after > 0.0
    }

    /// Feed autopilot input. `scene` is None while on the title card.
    pub fn drive(
        &mut self,
        input: &mut Input,
        scene: Option<&mut Scene>,
        title_ready: bool,
        dt: f32,
    ) {
        self.t += dt;
        let Some(mode) = self.mode.clone() else {
            return;
        };
        let id = match &scene {
            None => 0,
            Some(Scene::Menu(_)) => 1,
            Some(Scene::Gameplay(_)) => 2,
            Some(Scene::Preview(_)) => 3,
        };
        if id != self.last_scene {
            self.last_scene = id;
            self.scene_t = 0.0;
        }
        self.scene_t += dt;
        match scene {
            None => {
                if title_ready && self.scene_t > 1.0 {
                    input.inject(Action::Confirm);
                }
            }
            Some(Scene::Menu(_)) => {
                if mode == "menu" || self.scene_t < 1.5 {
                    return;
                }
                // menu order: play, training, settings, controls, records, preview
                let target = match mode.as_str() {
                    "tutorial" => 1,
                    "preview" => 5,
                    _ => 0,
                };
                let step = (self.scene_t * 4.0) as i32;
                let prev = ((self.scene_t - dt) * 4.0) as i32;
                if step != prev {
                    let k = step - 6;
                    if (0..target).contains(&k) {
                        input.inject(Action::Down);
                    } else if k == target + 1 {
                        input.inject(Action::Confirm);
                    } else if k == target + 4 && target <= 1 {
                        // game setup page opens on "Start!"
                        input.inject(Action::Confirm);
                    }
                }
            }
            Some(Scene::Gameplay(g)) => {
                let w = &mut g.world;
                let log = format!("stage={:?} outcome={:?}", w.waves.stage, w.outcome);
                if log != self.last_log {
                    println!(
                        "[autoplay] t={:.1}s game={:.1}s hp={} castle={:.0} kills={} {log}",
                        self.t, w.waves.total_time, w.players[0].hp, w.castle_hp, w.stats.kills
                    );
                    self.last_log = log;
                }
                if self.god {
                    for p in w.players.iter_mut() {
                        p.hp = w.bal.player.max_hp;
                    }
                    w.castle_hp = w.castle_hp.max(w.bal.castle.max_hp * 0.5);
                }
                if mode.starts_with("boss") && !self.jumped && self.scene_t > 0.5 {
                    self.jumped = true;
                    w.finish_tutorial();
                    w.waves.stage = crate::waves::Stage::Break(4);
                    w.waves.t = 6.0;
                    w.players[0].snow = w.bal.player.max_snow;
                    w.ult.charge = 100.0;
                }
                if !self.boss_set {
                    if let Some(b) = w.boss.as_mut() {
                        if b.targetable() {
                            let frac = match mode.as_str() {
                                "boss2" => Some(w.bal.boss.phase2_at - 0.01),
                                "boss3" => Some(w.bal.boss.phase3_at - 0.01),
                                _ => None,
                            };
                            self.boss_set = true;
                            if let Some(f) = frac {
                                // apply through the normal damage path so transitions run
                                let dmg = b.hp - b.max_hp * f;
                                let at = b.center();
                                if mode == "boss3" {
                                    let d1 = b.hp - b.max_hp * (w.bal.boss.phase2_at - 0.01);
                                    w.damage_boss(d1, at);
                                    if let Some(b) = w.boss.as_mut() {
                                        b.invuln = 0.0;
                                        b.state = crate::bosses::mouse_king::KState::Idle;
                                    }
                                    let d2 =
                                        w.boss.as_ref().map(|b| b.hp - b.max_hp * f).unwrap_or(0.0);
                                    w.damage_boss(d2, at);
                                } else {
                                    w.damage_boss(dmg, at);
                                }
                            }
                        }
                    }
                }
                self.bot(input, w, dt);
            }
            Some(Scene::Preview(_)) => {
                let step = (self.scene_t * 0.8) as i32;
                let prev = ((self.scene_t - dt) * 0.8) as i32;
                if step != prev {
                    input.inject(Action::Right);
                }
            }
        }
    }

    /// A simple defender: gather snow, keep a wall up, shoot the nearest mouse.
    fn bot(&mut self, input: &mut Input, w: &World, dt: f32) {
        self.bot_t += dt;
        let p = &w.players[0];
        let px = p.body.pos.x;
        let home = w.bal.world.castle_x + 420.0;
        let nearest = w
            .enemies
            .iter()
            .filter(|e| e.active() && !e.training || e.training && e.active())
            .min_by(|a, b| {
                (a.pos.x - px)
                    .abs()
                    .partial_cmp(&(b.pos.x - px).abs())
                    .unwrap()
            });
        let boss_x = w.boss.as_ref().filter(|b| b.targetable()).map(|b| b.pos.x);
        let threat_x = nearest.map(|e| e.pos.x).or(boss_x);
        let drift = w
            .drifts
            .iter()
            .filter(|d| d.amount > 4.0)
            .min_by(|a, b| (a.x - px).abs().partial_cmp(&(b.x - px).abs()).unwrap());
        // tutorial: do what the prompt asks
        if let Some((key, _)) = w.tutorial_prompt() {
            match key {
                "tut_move" => input.inject_move(1.0),
                "tut_jump" => {
                    if (self.bot_t * 2.0) as i32 % 2 == 0 {
                        input.inject(Action::Jump)
                    }
                }
                "tut_collect" => {
                    if let Some(d) = drift {
                        if (d.x - px).abs() > 40.0 {
                            input.inject_move((d.x - px).signum());
                        } else {
                            input.inject(Action::Collect);
                        }
                    }
                }
                "tut_shoot" => {
                    if let Some(x) = threat_x {
                        if (x - px).signum() != p.facing {
                            input.inject_move((x - px).signum());
                        }
                    }
                    input.inject(Action::Shoot);
                }
                "tut_build" => {
                    if (self.bot_t * 3.0) as i32 % 2 == 0 {
                        input.inject(Action::Build)
                    }
                }
                "tut_slide" => {
                    if let Some(z) = w.ice.first() {
                        let target = z.x0 - 60.0;
                        if (px - target).abs() > 30.0 && px < z.x0 {
                            input.inject_move((target - px).signum());
                        } else {
                            input.inject_move(1.0);
                            if (self.bot_t * 2.0) as i32 % 2 == 0 {
                                input.inject(Action::Slide);
                            }
                        }
                    }
                }
                _ => {
                    if (self.bot_t * 0.5) as i32 % 2 == 0 {
                        input.inject(Action::Roll);
                        input.inject_move(1.0);
                    }
                }
            }
            return;
        }
        if w.ult.ready() && (threat_x.is_some()) {
            input.inject(Action::Ult);
        }
        if p.snow < 12.0 {
            if let Some(d) = drift {
                if (d.x - px).abs() > 40.0 {
                    input.inject_move((d.x - px).signum());
                } else {
                    input.inject(Action::Collect);
                }
                return;
            }
        }
        let walls = w.structures.iter().filter(|s| s.alive).count();
        if walls < 3 && p.snow > 40.0 && (self.bot_t as i32) % 3 == 0 {
            let kinds = [BuildKind::Wall, BuildKind::Tower, BuildKind::Snowman];
            if p.selected != kinds[walls % 3] {
                input.inject(Action::SelectNext);
            } else {
                input.inject(Action::Build);
            }
        }
        if let Some(x) = threat_x {
            let dir = (x - px).signum();
            let dist = (x - px).abs();
            if dir != p.facing {
                input.inject_move(dir);
            } else if dist > 600.0 {
                input.inject_move(dir * 0.6);
            } else if dist < 120.0 {
                input.inject(Action::Slash);
            }
            input.inject(Action::Shoot);
            if dist < 260.0 && (self.bot_t * 1.3) as i32 % 3 == 0 {
                input.inject(Action::Jump);
            }
        } else if (px - home).abs() > 60.0 {
            input.inject_move((home - px).signum());
        }
    }

    /// Returns true when the process should exit.
    pub fn after_frame(&mut self, dt: f32) -> bool {
        if let Some(dir) = &self.shots_dir {
            self.shot_t += dt;
            if self.shot_t >= self.shot_every {
                self.shot_t = 0.0;
                let img = macroquad::texture::get_screen_data();
                let path = format!("{dir}/shot_{:03}.png", self.shot_n);
                let _ = std::fs::create_dir_all(dir);
                img.export_png(&path);
                self.shot_n += 1;
            }
        }
        self.quit_after > 0.0 && self.t > self.quit_after
    }
}
