//! Gameplay scene: fixed-step simulation, layered drawing of the arena,
//! pause menu, victory / defeat sequences and the results card.

use crate::assets::Assets;
use crate::bosses::mouse_king::{KState, MouseKing};
use crate::enemies::{EState, Enemy, EnemyKind};
use crate::game::Ctx;
use crate::input::{Action, PlayerCmd, TouchButton, TAP_ACTIONS};
use crate::physics::FIXED_DT;
use crate::player::{PState, HERO_SCALE};
use crate::projectiles::ProjKind;
use crate::rendering::{
    draw_frame, glow, lerp_color, palette, sprite, tile_h, with_alpha, Renderer, Sprite, VH, VW,
};
use crate::scenes::result;
use crate::scenes::SceneCmd;
use crate::ui::{self, TextStyle};
use crate::settings::GameMode;
use crate::world::{BuildKind, HazardKind, HeroSetup, Outcome, World};
use macroquad::prelude::*;
use nanoserde::DeJson;

#[derive(DeJson)]
struct Layers {
    house_windows: Vec<Vec<f32>>,
}

pub struct GameplayScene {
    pub world: World,
    pub mode: GameMode,
    acc: f32,
    pending_actions: [[bool; TAP_ACTIONS.len()]; 2],
    paused: bool,
    pause_sel: usize,
    windows: Vec<Vec2>,
    last_cam_x: f32,
    blizzard: crate::particles::Blizzard,
    results_shown: bool,
    result_sel: usize,
    record: bool,
    music_stage: u8,
}

impl GameplayScene {
    pub fn new(ctx: &mut Ctx, tutorial: bool) -> GameplayScene {
        let mode = ctx.settings.mode();
        let p1 = HeroSetup {
            character: ctx.settings.character,
            ai: false,
        };
        let p2 = ctx.settings.partner_character();
        let heroes = match mode {
            GameMode::Solo => vec![p1],
            GameMode::WithAi => vec![p1, HeroSetup { character: p2, ai: true }],
            GameMode::Duo => vec![p1, HeroSetup { character: p2, ai: false }],
        };
        let world = World::new(
            ctx.balance.clone().for_difficulty(ctx.settings.difficulty()),
            ctx.clips.clone(),
            ctx.quality.particles,
            ctx.settings.effects,
            tutorial,
            &heroes,
        );
        ctx.input.set_dual(mode == GameMode::Duo);
        let windows =
            Layers::deserialize_json(include_str!("../../assets/environment/layers.json"))
                .map(|l| {
                    l.house_windows
                        .iter()
                        .filter(|v| v.len() == 2)
                        .map(|v| vec2(v[0], v[1]))
                        .collect()
                })
                .unwrap_or_default();
        ctx.input.gameplay_touch = true;
        ctx.audio.play_music(&ctx.assets, "music_battle");
        GameplayScene {
            last_cam_x: world.cam.center.x,
            world,
            mode,
            acc: 0.0,
            pending_actions: [[false; TAP_ACTIONS.len()]; 2],
            paused: false,
            pause_sel: 0,
            windows,
            blizzard: crate::particles::Blizzard::new(ctx.quality.flakes),
            results_shown: false,
            result_sel: 0,
            record: false,
            music_stage: 0,
        }
    }

    pub fn iris_focus(&self) -> Vec2 {
        let w = &self.world;
        let p = w.players[0].body.pos - vec2(0.0, 70.0);
        let c = w.cam.view_center();
        (p - c) * w.cam.zoom + vec2(VW * 0.5, VH * 0.5)
    }

    pub fn update(&mut self, ctx: &mut Ctx, system_pause: bool) -> Option<SceneCmd> {
        let dt = ctx.dt;
        if system_pause && !self.paused && self.world.outcome.is_none() {
            self.paused = true;
            self.pause_sel = 0;
            self.pending_actions = [[false; TAP_ACTIONS.len()]; 2];
        }
        // touch button visibility follows context
        self.update_touch_buttons(ctx);
        if ctx.input.pressed(Action::Pause) && self.world.outcome.is_none() {
            self.paused = !self.paused;
            self.pause_sel = 0;
            self.pending_actions = [[false; TAP_ACTIONS.len()]; 2];
            ctx.click();
            ctx.input.consume_all();
        }
        if self.paused {
            return self.update_pause(ctx);
        }
        if self.results_shown {
            return self.update_results(ctx);
        }
        if ctx.input.pressed(Action::Skip) {
            self.world.finish_tutorial();
        }
        self.world.particles.set_cap(ctx.quality.particles);
        self.world.particles.density =
            0.4 + 0.6 * ctx.settings.effects * if ctx.quality.level == 0 { 0.6 } else { 1.0 };
        self.world.cam.effects = ctx.settings.effects;
        // Keep single-tap actions until a physics tick consumes them. At high
        // display refresh rates a rendered frame may contain no 120 Hz tick.
        for pi in 0..2 {
            for (i, action) in TAP_ACTIONS.iter().enumerate() {
                self.pending_actions[pi][i] |= ctx.input.cmds[pi].pressed(*action);
            }
        }
        self.acc += dt;
        let mut first = true;
        let mut steps = 0;
        while self.acc >= FIXED_DT && steps < 12 {
            let mut cmds: [PlayerCmd; 2] = ctx.input.cmds;
            if first {
                for (pi, cmd) in cmds.iter_mut().enumerate() {
                    for (i, action) in TAP_ACTIONS.iter().enumerate() {
                        if self.pending_actions[pi][i] {
                            cmd.inject_pressed(*action);
                        }
                    }
                }
                self.pending_actions = [[false; TAP_ACTIONS.len()]; 2];
                first = false;
            } else {
                for c in cmds.iter_mut() {
                    c.consume_edges();
                }
            }
            self.world.step(&cmds, FIXED_DT);
            self.acc -= FIXED_DT;
            steps += 1;
        }
        if self.world.duck {
            self.world.duck = false;
            ctx.audio.duck(0.4);
        }
        // platform collapse animation
        for p in self.world.platforms.iter_mut() {
            if p.fall > 0.0 {
                p.fall += dt;
                p.y += 500.0 * p.fall * dt;
                if p.fall > 1.6 {
                    p.alive = false;
                }
            }
        }
        // weather visuals
        if self.blizzard.max != ctx.quality.flakes {
            self.blizzard.set_max(ctx.quality.flakes);
        }
        self.blizzard.intensity = self.world.storm;
        self.blizzard.wind = self.world.wind;
        let cx = self.world.cam.center.x;
        self.blizzard.update(dt, cx - self.last_cam_x);
        self.last_cam_x = cx;
        // sound queue
        for (k, v) in self.world.sfx.drain(..) {
            ctx.audio.sfx(&ctx.assets, k, v);
        }
        ctx.audio
            .set_loop(&ctx.assets, "wind", 0.15 + 0.45 * self.world.storm);
        self.update_music(ctx);
        // outcome → results
        if let Some(o) = self.world.outcome {
            let delay = if o == Outcome::Victory { 7.0 } else { 3.0 };
            if self.world.outcome_t > delay && !self.results_shown {
                self.results_shown = true;
                self.result_sel = 0;
                let won = o == Outcome::Victory;
                let score = result::final_score(&self.world);
                self.record = ctx.records.submit(won, self.world.waves.total_time, score);
                ctx.input.consume_all();
            }
        }
        None
    }

    fn update_music(&mut self, ctx: &mut Ctx) {
        let w = &self.world;
        let stage = match (w.outcome, &w.boss) {
            (Some(Outcome::Victory), _) => 3,
            (Some(_), _) => 4,
            (None, Some(_)) => 2,
            _ => 1,
        };
        if stage != self.music_stage {
            self.music_stage = stage;
            let key = match stage {
                1 => "music_battle",
                2 => "music_boss",
                3 => "music_victory",
                _ => "music_defeat",
            };
            ctx.audio.play_music(&ctx.assets, key);
            if stage >= 3 {
                ctx.audio.stop_loops(&ctx.assets);
            }
        }
    }

    fn update_touch_buttons(&mut self, ctx: &mut Ctx) {
        let w = &self.world;
        let near_drift = |pi: usize| {
            let px = w.players[pi].body.pos.x;
            w.drifts
                .iter()
                .any(|d| (d.x - px).abs() < w.bal.player.collect_range + d.radius() && d.amount > 1.0)
        };
        let tutorial = w.tutorial_prompt().is_some();
        let ult_ready = w.ult.ready();
        let playing = w.outcome.is_none() && !self.paused;
        for b in ctx.input.buttons.iter_mut() {
            let pi = (b.owner as usize).min(w.players.len() - 1);
            b.visible = playing;
            b.highlight = true;
            match b.kind {
                TouchButton::Collect => b.highlight = near_drift(pi),
                TouchButton::Roll => b.highlight = w.players[pi].snow >= w.bal.snow.roll_cost,
                TouchButton::Ult => b.highlight = ult_ready,
                TouchButton::Skip => b.visible = playing && tutorial,
                TouchButton::Pause => b.visible = w.outcome.is_none(),
                _ => {}
            }
        }
        ctx.input.gameplay_touch = true;
    }

    fn pause_items(&self) -> [&'static str; 6] {
        ["resume", "music", "sfx", "restart", "fullscreen", "to_menu"]
    }

    fn adjust_volume(ctx: &mut Ctx, item: &str, dir: f32) {
        let v = if item == "music" {
            &mut ctx.settings.music
        } else {
            &mut ctx.settings.sfx
        };
        *v = ((*v + dir * 0.1) * 10.0).round().clamp(0.0, 10.0) / 10.0;
        ctx.settings.save();
        ctx.apply_settings();
    }

    fn update_pause(&mut self, ctx: &mut Ctx) -> Option<SceneCmd> {
        let items = self.pause_items();
        if ctx.input.pressed(Action::Down) {
            self.pause_sel = (self.pause_sel + 1) % items.len();
            ctx.click();
        }
        if ctx.input.pressed(Action::Up) {
            self.pause_sel = (self.pause_sel + items.len() - 1) % items.len();
            ctx.click();
        }
        let sel_item = items[self.pause_sel];
        if (sel_item == "music" || sel_item == "sfx")
            && (ctx.input.pressed(Action::Left) || ctx.input.pressed(Action::Right))
        {
            let dir = if ctx.input.pressed(Action::Left) { -1.0 } else { 1.0 };
            Self::adjust_volume(ctx, sel_item, dir);
            ctx.click();
        }
        let mut chosen: Option<usize> = None;
        for (i, _) in items.iter().enumerate() {
            let r = pause_rect(i);
            if ctx.input.taps.iter().any(|p| r.contains(*p)) {
                chosen = Some(i);
            }
            if r.contains(ctx.input.pointer) && ctx.input.device != crate::input::Device::Touch {
                self.pause_sel = i;
            }
        }
        if ctx.input.pressed(Action::Confirm) {
            chosen = Some(self.pause_sel);
        }
        if let Some(i) = chosen {
            ctx.click();
            match items[i] {
                "resume" => self.paused = false,
                "music" | "sfx" => {
                    let dir = if ctx.input.taps.iter().any(|p| pause_rect(i).contains(*p) && p.x < 640.0) { -1.0 } else { 1.0 };
                    Self::adjust_volume(ctx, items[i], dir);
                }
                "restart" => {
                    ctx.audio.stop_loops(&ctx.assets);
                    return Some(SceneCmd::Play { tutorial: false });
                }
                "fullscreen" => crate::platform::toggle_fullscreen(),
                _ => {
                    ctx.audio.stop_loops(&ctx.assets);
                    return Some(SceneCmd::Menu);
                }
            }
        }
        None
    }

    fn update_results(&mut self, ctx: &mut Ctx) -> Option<SceneCmd> {
        // keep the world alive behind the card (sunrise, celebration)
        let dt = ctx.dt;
        self.world.step(&[PlayerCmd::default(); 2], dt.min(1.0 / 30.0));
        self.blizzard.intensity = self.world.storm;
        self.blizzard.update(dt, 0.0);
        for (k, v) in self.world.sfx.drain(..) {
            ctx.audio.sfx(&ctx.assets, k, v * 0.6);
        }
        match result::update(ctx, &mut self.result_sel) {
            Some(0) => {
                ctx.audio.stop_loops(&ctx.assets);
                Some(SceneCmd::Play { tutorial: false })
            }
            Some(_) => {
                ctx.audio.stop_loops(&ctx.assets);
                Some(SceneCmd::Menu)
            }
            None => None,
        }
    }

    pub fn draw(&mut self, ctx: &mut Ctx) {
        let w = &self.world;
        ctx.renderer.warmth = w.sunrise * 0.8;
        ctx.renderer.frost = w.frost_flash * ctx.settings.effects.max(0.3);
        ctx.renderer.desaturate = 0.1
            + if w.outcome.map(|o| o != Outcome::Victory).unwrap_or(false) {
                (w.outcome_t * 0.3).min(0.6)
            } else {
                0.0
            };
        draw_scene(ctx, w, &self.windows, &self.blizzard);
        let a = &ctx.assets;
        ctx.renderer.begin_ui();
        if w.outcome.is_none() || !self.results_shown {
            ui::hud(
                a,
                w,
                &ctx.input,
                &ctx.strings,
                ctx.settings.lang(),
                ctx.time,
            );
        }
        if ctx.input.show_touch() && w.outcome.is_none() && !self.paused {
            ui::touch_controls(a, &ctx.input, w, ctx.settings.touch_opacity, ctx.time);
        }
        if let Some(o) = w.outcome {
            if !self.results_shown {
                let k = (w.outcome_t * 1.5).min(1.0);
                let (key, col) = match o {
                    Outcome::Victory => ("victory", palette::OLD_GOLD),
                    _ => ("defeat", Color::new(0.75, 0.87, 1.0, 1.0)),
                };
                if w.outcome_t > 0.6 {
                    let st = TextStyle {
                        size: 84.0 + (1.0 - k) * 40.0,
                        color: with_alpha(col, k),
                        outline: 6.0,
                        outline_color: palette::INK,
                        shadow: true,
                        align: ui::Align::Center,
                        font: ui::FontKind::Title,
                    };
                    ui::text(a, &ctx.tr(key), 640.0, 300.0, &st);
                    let sub = match o {
                        Outcome::Victory => ctx.tr("sunrise"),
                        Outcome::DefeatCastle => ctx.tr("defeat_castle"),
                        Outcome::DefeatHero => ctx.tr(if self.world.players.len() > 1 { "defeat_heroes" } else { "defeat_hero" }),
                    };
                    ui::text(
                        a,
                        &sub,
                        640.0,
                        360.0,
                        &TextStyle::body(28.0, with_alpha(palette::OLD_SNOW, k))
                            .center()
                            .outlined(2.0),
                    );
                }
            } else {
                result::draw(ctx, w, self.result_sel, self.record);
            }
        }
        if self.paused {
            draw_rectangle(0.0, 0.0, VW, VH, Color::new(0.05, 0.07, 0.1, 0.55));
            ui::panel(a, Rect::new(420.0, 52.0, 440.0, 616.0), 1.0);
            ui::text(
                a,
                &ctx.tr("paused"),
                640.0,
                128.0,
                &ui::TextStyle::title(56.0),
            );
            for (i, item) in self.pause_items().iter().enumerate() {
                let label = match *item {
                    "music" => format!("{} ‹ {:.0}% ›", ctx.tr(item), ctx.settings.music * 100.0),
                    "sfx" => format!("{} ‹ {:.0}% ›", ctx.tr(item), ctx.settings.sfx * 100.0),
                    _ => ctx.tr(item),
                };
                ui::button(a, &ctx.input, pause_rect(i), &label, i == self.pause_sel, ctx.time);
            }
            ui::text(
                a,
                &ctx.tr(self.mode.key()),
                640.0,
                648.0,
                &TextStyle::body(18.0, palette::INK).center(),
            );
        }
    }
}

fn pause_rect(i: usize) -> Rect {
    Rect::new(480.0, 160.0 + i as f32 * 74.0, 320.0, 60.0)
}

// ======================================================================= drawing

/// Sky, moon, far castle, clouds, hills, houses (parallax) in screen space.
pub fn draw_backdrop(ctx: &Ctx, cam_left: f32, t: f32, storm: f32, sunrise: f32, windows: &[Vec2]) {
    let a = &ctx.assets;
    let sky_night = palette::WINTER_NIGHT;
    let sky_dawn = Color::new(0.93, 0.70, 0.55, 1.0);
    let sky = lerp_color(sky_night, sky_dawn, sunrise * 0.8);
    draw_rectangle(0.0, 0.0, VW, VH, sky);
    if let Some(bg) = a.tex("environment/bg_far.png") {
        let w = 1408.0;
        let h = w * bg.height() / bg.width();
        let x = -cam_left * 0.05 - 20.0;
        let tint = lerp_color(
            Color::new(0.86, 0.9, 0.98, 1.0),
            Color::new(1.0, 0.86, 0.75, 1.0),
            sunrise,
        );
        draw_texture_ex(
            bg,
            x,
            -70.0,
            tint,
            DrawTextureParams {
                dest_size: Some(vec2(w, h)),
                ..Default::default()
            },
        );
        // moon glow
        let moon = vec2(x + 432.0, -70.0 + 180.0);
        glow(
            a,
            moon,
            190.0 + (t * 0.7).sin() * 6.0,
            with_alpha(Color::new(1.0, 0.95, 0.8, 1.0), 0.35 * (1.0 - sunrise)),
        );
        // dawn sun
        if sunrise > 0.01 {
            let sun = vec2(980.0, 520.0 - sunrise * 330.0);
            glow(
                a,
                sun,
                380.0,
                with_alpha(Color::new(1.0, 0.8, 0.5, 1.0), sunrise * 0.8),
            );
            glow(
                a,
                sun,
                130.0,
                with_alpha(Color::new(1.0, 0.95, 0.8, 1.0), sunrise),
            );
        }
    }
    // drifting clouds
    if let Some((tex, f)) = a.frame("fx", "u_cloud") {
        for i in 0..5 {
            let speed = 6.0 + i as f32 * 3.0;
            let span = 1700.0;
            let x = ((i as f32 * 397.0 + t * speed - cam_left * 0.08) % span + span) % span - 200.0;
            let y = 40.0 + (i % 3) as f32 * 55.0;
            let c = with_alpha(
                lerp_color(palette::ICE_FOG, Color::new(1.0, 0.85, 0.8, 1.0), sunrise),
                0.45 + storm * 0.25,
            );
            draw_frame(
                tex,
                &f,
                vec2(x, y),
                &Sprite {
                    scale: 1.3 + (i % 2) as f32 * 0.5,
                    color: c,
                    ..Default::default()
                },
            );
        }
    }
    // Karaganda terrikons (spoil heaps) and a mine headframe on the horizon
    draw_terrikons(cam_left, sunrise);
    // storm haze
    draw_rectangle(0.0, 0.0, VW, VH, with_alpha(palette::ICE_FOG, storm * 0.18));
    if let Some(h) = a.tex("environment/hills.png") {
        let tint = lerp_color(
            Color::new(0.82, 0.88, 0.96, 1.0),
            Color::new(1.0, 0.9, 0.85, 1.0),
            sunrise,
        );
        tile_h(h, -10.0, VW + 10.0, 330.0, 1.0, -cam_left * 0.25, tint);
    }
    if let Some(h) = a.tex("environment/houses.png") {
        let off = -cam_left * 0.5;
        tile_h(h, -10.0, VW + 10.0, 398.0, 1.0, off, WHITE);
        // flickering warm windows
        let w = h.width();
        for (i, win) in windows.iter().enumerate() {
            for rep in -1..2 {
                let x = win.x + off + rep as f32 * w;
                let x = x - ((off / w).floor()) * w;
                if !(-60.0..VW + 60.0).contains(&x) {
                    continue;
                }
                let fl =
                    0.75 + 0.25 * ((t * 3.0 + i as f32 * 1.7).sin() * (t * 7.3 + i as f32).sin());
                glow(
                    a,
                    vec2(x, 398.0 + win.y),
                    46.0,
                    with_alpha(palette::WARM, 0.55 * fl * (1.0 - sunrise * 0.7)),
                );
            }
        }
    }
}

fn draw_terrikons(cam_left: f32, sunrise: f32) {
    let span = 2200.0;
    let off = -cam_left * 0.15;
    let body = lerp_color(
        Color::new(0.33, 0.4, 0.5, 1.0),
        Color::new(0.6, 0.5, 0.52, 1.0),
        sunrise * 0.6,
    );
    let snow = lerp_color(
        Color::new(0.82, 0.86, 0.92, 1.0),
        Color::new(1.0, 0.9, 0.85, 1.0),
        sunrise,
    );
    let base_y = 372.0;
    for rep in -1..2 {
        let ox = ((off % span) + span) % span - span + rep as f32 * span;
        for (cx, hw, h) in [
            (260.0, 170.0, 120.0),
            (470.0, 120.0, 85.0),
            (1500.0, 200.0, 140.0),
        ] {
            let x = ox + cx;
            if x + hw < -50.0 || x - hw > VW + 50.0 {
                continue;
            }
            let top = vec2(x, base_y - h);
            draw_triangle(
                vec2(x - hw - 3.0, base_y),
                vec2(x + hw + 3.0, base_y),
                top - vec2(0.0, 3.0),
                palette::INK,
            );
            draw_triangle(vec2(x - hw, base_y), vec2(x + hw, base_y), top, body);
            let k = 0.28;
            draw_triangle(
                top,
                top + vec2(-hw * k, h * k),
                top + vec2(hw * k, h * k),
                snow,
            );
        }
        // headframe (копёр)
        let hx = ox + 1050.0;
        if hx > -100.0 && hx < VW + 100.0 {
            let c = palette::INK;
            draw_line(hx - 30.0, base_y, hx, base_y - 120.0, 5.0, c);
            draw_line(hx + 30.0, base_y, hx, base_y - 120.0, 5.0, c);
            draw_line(hx + 30.0, base_y, hx + 60.0, base_y - 70.0, 4.0, c);
            draw_line(hx - 18.0, base_y - 50.0, hx + 18.0, base_y - 50.0, 3.0, c);
            draw_circle_lines(hx, base_y - 120.0, 13.0, 4.0, c);
            draw_rectangle(hx + 40.0, base_y - 40.0, 70.0, 40.0, c);
            draw_rectangle(
                hx + 50.0,
                base_y - 30.0,
                10.0,
                10.0,
                with_alpha(palette::WARM, 0.8 * (1.0 - sunrise)),
            );
            draw_rectangle(
                hx + 80.0,
                base_y - 30.0,
                10.0,
                10.0,
                with_alpha(palette::WARM, 0.8 * (1.0 - sunrise)),
            );
        }
    }
}

/// Frame of a 4-frame environment cycle from `env_anim` (Snow_Siege_Environment_Frames):
/// `phase` desynchronises copies, `fps` is the cycle's rate from animations.json.
pub fn env_frame(name: &str, t: f32, fps: f32, phase: f32) -> String {
    let i = ((t * fps + phase * 4.0).floor() as i64).rem_euclid(4);
    format!("{name}_{i}")
}

/// Wind gusts drifting across the sky in storms (screen space).
fn draw_wind_gusts(a: &Assets, r: &Renderer, w: &World, t: f32) {
    let strength = (w.storm * 1.2 + (w.wind.abs() / 260.0) * 0.5).clamp(0.0, 1.0);
    if strength < 0.12 {
        return;
    }
    let dir = if w.wind < -1.0 { -1.0 } else { 1.0 };
    let n = (2.0 + strength * 4.0) as usize;
    for k in 0..n {
        let kf = k as f32;
        let speed = 0.16 + 0.05 * (kf * 1.7).sin().abs();
        let ph = (t * speed + kf * 0.37).fract();
        let x = if dir > 0.0 { -200.0 + ph * 1680.0 } else { 1480.0 - ph * 1680.0 };
        let y = 120.0 + (kf * 97.0) % 330.0 + (t * 0.9 + kf).sin() * 14.0;
        let alpha = (ph * std::f32::consts::PI).sin() * (0.45 + 0.25 * strength);
        let name = env_frame("wind_gust", t, 8.0, kf * 0.3);
        sprite(
            a,
            r,
            "env_anim",
            &name,
            vec2(x, y),
            &Sprite {
                scale: 0.3 + 0.4 * ((kf * 0.61).sin() * 0.5 + 0.5),
                flip: dir < 0.0,
                color: with_alpha(WHITE, alpha),
                ..Default::default()
            },
        );
    }
}

pub fn draw_scene(ctx: &Ctx, w: &World, windows: &[Vec2], bliz: &crate::particles::Blizzard) {
    let a = &ctx.assets;
    let r = &ctx.renderer;
    let t = ctx.time;
    let g = w.ground();
    r.begin_ui();
    r.clear(palette::WINTER_NIGHT);
    draw_backdrop(ctx, w.cam.left(), t, w.storm, w.sunrise, windows);
    bliz.draw(a, 0, 0.8);
    draw_wind_gusts(a, r, w, t);

    let center = w.cam.view_center();
    r.begin_world(center, w.cam.zoom, w.cam.rot);
    let left = w.cam.left() - 200.0;
    let right = w.cam.right() + 200.0;

    // lamps
    for (i, lx) in [640.0, 1330.0, 1880.0, 2520.0].iter().enumerate() {
        if *lx < left || *lx > right {
            continue;
        }
        if let Some(tex) = a.tex("environment/lamp.png") {
            draw_texture_ex(
                tex,
                lx - 40.0,
                g - 252.0,
                WHITE,
                DrawTextureParams::default(),
            );
            // animated lantern head (flickering flame) over the painted one
            sprite(
                a,
                r,
                "env_anim",
                &env_frame("lantern_top", t, 5.0, i as f32 * 0.29),
                vec2(*lx, g - 175.0),
                &Sprite {
                    scale: 0.265,
                    ..Default::default()
                },
            );
            let fl = 0.85 + 0.15 * (t * 9.0 + i as f32).sin() * (t * 3.1).cos();
            glow(
                a,
                vec2(*lx, g - 205.0),
                120.0 * fl,
                with_alpha(palette::WARM, 0.45 * (1.0 - w.sunrise * 0.8)),
            );
            glow(
                a,
                vec2(*lx, g - 205.0),
                40.0,
                with_alpha(
                    Color::new(1.0, 0.95, 0.8, 1.0),
                    0.7 * (1.0 - w.sunrise * 0.8),
                ),
            );
        }
    }
    draw_castle(a, r, w, t);
    draw_sign(ctx, w, t);
    draw_toys(a, w, t);
    // ground
    if let Some(tex) = a.tex("environment/ground.png") {
        tile_h(tex, left, right, g - 16.0, 1.0, 0.0, WHITE);
        draw_rectangle(
            left,
            g + 200.0,
            right - left,
            400.0,
            Color::new(0.58, 0.66, 0.74, 1.0),
        );
    }
    // ice & puddles
    for z in &w.ice {
        if z.x1 < left || z.x0 > right {
            continue;
        }
        draw_ice(a, z, g, t);
    }
    for fp in &w.footprints {
        sprite(
            a,
            r,
            "fx",
            "footprint",
            vec2(fp.x, g + 8.0 + fp.y_off),
            &Sprite {
                scale: 0.9,
                color: with_alpha(WHITE, 1.0 - fp.age),
                ..Default::default()
            },
        );
    }
    // drifts
    for d in &w.drifts {
        if d.x < left || d.x > right {
            continue;
        }
        let f = d.fill();
        let name = if f > 0.66 {
            "drift_large"
        } else if f > 0.3 {
            "drift_medium"
        } else {
            "drift_small"
        };
        let sh = (t * 40.0).sin() * 3.0 * d.shake;
        let sc = 0.55 + 0.6 * f.max(0.08);
        // full drifts glitter now and then (ground_sparkle cycle, 9 fps)
        let ph = (t * 0.23 + d.x * 0.0137).fract();
        if f > 0.45 && ph < 0.44 {
            sprite(
                a,
                r,
                "env_anim",
                &env_frame("ground_sparkle", ph / 0.44, 4.0, 0.0),
                vec2(d.x + 30.0, g - 8.0),
                &Sprite {
                    scale: 0.3 * sc,
                    color: with_alpha(WHITE, (ph / 0.44 * std::f32::consts::PI).sin() * 0.85),
                    ..Default::default()
                },
            );
        }
        let near = w.players.iter().any(|p| {
            !p.ai
                && p.alive()
                && (d.x - p.body.pos.x).abs() < w.bal.player.collect_range + d.radius()
        }) && d.amount > 1.0;
        if near {
            glow(
                a,
                vec2(d.x, g - 30.0),
                90.0,
                with_alpha(Color::new(0.8, 0.9, 1.0, 1.0), 0.25 + 0.1 * (t * 4.0).sin()),
            );
        }
        sprite(
            a,
            r,
            "snow",
            name,
            vec2(d.x + sh, g + 10.0),
            &Sprite {
                scale: sc,
                sx: 1.0 + d.shake * 0.05,
                sy: 1.0 - d.shake * 0.05,
                ..Default::default()
            },
        );
    }
    // platforms
    for p in &w.platforms {
        if !p.alive {
            continue;
        }
        let wob = if p.fall > 0.0 {
            (t * 30.0).sin() * 0.05
        } else {
            0.0
        };
        let wdt = p.x1 - p.x0;
        if let Some((_, f)) = a.frame("snow", p.sprite) {
            let sc = wdt / f.rect.w * 1.1;
            sprite(
                a,
                r,
                "snow",
                p.sprite,
                vec2(p.center_x(), p.y),
                &Sprite {
                    scale: sc,
                    rot: wob,
                    ..Default::default()
                },
            );
        }
    }
    // gift barricades
    for o in &w.obstacles {
        if !o.alive {
            continue;
        }
        let sh = (t * 50.0).sin() * 4.0 * o.shake;
        sprite(
            a,
            r,
            "ui",
            "gift",
            vec2(o.x + sh, g - 40.0),
            &Sprite {
                scale: 0.85,
                ..Default::default()
            },
        );
    }
    // forts
    for s in &w.structures {
        draw_structure(a, r, s, g, t);
    }
    for pi in 0..w.players.len() {
        if !w.players[pi].ai {
            draw_build_preview(a, r, w, pi, t);
        }
    }
    for k in &w.pickups {
        let bob = (k.t * 5.0).sin() * 4.0;
        glow(a, k.pos, 50.0, with_alpha(palette::WARM, 0.5));
        if k.kind == 1 {
            draw_baursak(k.pos + vec2(0.0, bob), (k.t * 3.0).sin() * 0.2);
        } else {
            sprite(
                a,
                r,
                "ui",
                "gift",
                k.pos + vec2(0.0, bob),
                &Sprite {
                    scale: 0.35,
                    rot: (k.t * 3.0).sin() * 0.2,
                    ..Default::default()
                },
            );
        }
    }
    draw_hazards_back(a, r, w, t);
    for b in &w.rolls {
        if !b.alive {
            continue;
        }
        let sc = b.radius / 42.0;
        sprite(
            a,
            r,
            "snow",
            "ball_giant",
            b.pos,
            &Sprite {
                scale: sc,
                rot: b.rot,
                ..Default::default()
            },
        );
    }
    if let Some(boss) = &w.boss {
        draw_boss(a, r, boss, w, t);
    }
    for e in &w.enemies {
        if e.pos.x < left || e.pos.x > right {
            continue;
        }
        draw_enemy(a, r, e, &w.clips, t);
    }
    // downed heroes behind, the living in front, player one on top
    let mut order: Vec<usize> = (0..w.players.len()).collect();
    order.sort_by_key(|&i| (w.players[i].alive(), std::cmp::Reverse(i)));
    let ai_label = ctx.tr("ai_tag");
    for pi in order {
        draw_player(a, r, w, pi, t, &ai_label);
    }
    draw_projectiles(a, r, w, t);
    draw_ult(a, r, w, t);
    draw_hazards_front(a, r, w, t);
    w.particles.draw(a, false);
    w.particles.draw(a, true);
    // one-shot magic bursts (revive, hearts): magic_burst cycle, 10 fps, no loop
    for (pos, age) in &w.magic_bursts {
        let i = ((age * 10.0) as usize).min(3);
        sprite(
            a,
            r,
            "env_anim",
            &format!("magic_burst_{i}"),
            *pos,
            &Sprite {
                scale: 0.55,
                color: with_alpha(WHITE, (1.0 - (age - 0.4).max(0.0) * 5.0).clamp(0.0, 1.0)),
                ..Default::default()
            },
        );
    }
    // foreground silhouettes
    if let Some(tex) = a.tex("environment/foreground.png") {
        let off = -(w.cam.left() * 0.25);
        let c = Color::new(0.16, 0.22, 0.29, 0.92);
        tile_h(tex, left - 100.0, right + 100.0, g + 70.0, 1.2, off, c);
    }

    r.begin_ui();
    bliz.draw(a, 1, 1.0);
    bliz.draw(a, 2, 0.9);
}

fn draw_castle(a: &Assets, r: &Renderer, w: &World, t: f32) {
    let g = w.ground();
    if let Some(tex) = a.tex("environment/castle.png") {
        let cw = tex.width() * 1.05;
        let ch = tex.height() * 1.05;
        let x = w.bal.world.castle_x - cw + 60.0;
        let y = g - ch + 22.0;
        let hurt = w.castle_flash;
        let col = lerp_color(WHITE, Color::new(1.0, 0.55, 0.5, 1.0), hurt);
        let sh = (t * 70.0).sin() * 4.0 * hurt;
        // warm gate & windows glow
        glow(
            a,
            vec2(x + cw * 0.5, y + ch * 0.68),
            110.0,
            with_alpha(palette::WARM, 0.35 * (1.0 - w.sunrise * 0.6)),
        );
        // flags on the towers
        for (fx, fy) in [(0.23, 0.08), (0.5, 0.0), (0.77, 0.08)] {
            let pole = vec2(x + cw * fx, y + ch * fy + 6.0);
            if !w.kz_egg {
                // animated pennants are drawn over the painted ones below
                continue;
            }
            draw_line(pole.x, pole.y, pole.x, pole.y - 46.0, 4.0, palette::INK);
            if w.kz_egg {
                // sky-blue flag with a golden sun (Kazakhstan) — Karaganda easter egg
                let wind = w.wind.abs() / 200.0;
                for i in 0..8 {
                    let u0 = i as f32 / 8.0;
                    let wave = ((t * (5.0 + wind * 6.0)) - u0 * 5.0 + fx * 9.0).sin()
                        * 5.0
                        * u0
                        * (0.6 + wind);
                    draw_rectangle(
                        pole.x + u0 * 54.0,
                        pole.y - 46.0 + wave,
                        7.6,
                        32.0,
                        Color::new(0.0, 0.69, 0.79, 1.0),
                    );
                }
                let wave = ((t * 5.0) - 2.5 + fx * 9.0).sin() * 2.5;
                draw_circle(pole.x + 27.0, pole.y - 30.0 + wave, 7.0, palette::OLD_GOLD);
                draw_rectangle_lines(
                    pole.x,
                    pole.y - 46.0,
                    56.0,
                    33.0,
                    2.0,
                    with_alpha(palette::INK, 0.5),
                );
                continue;
            }
            if let Some(ft) = a.tex("environment/flag.png") {
                let wind = w.wind.abs() / 200.0;
                let segs = 8;
                let fw = ft.width() * 0.55;
                let fh = ft.height() * 0.55;
                for i in 0..segs {
                    let u0 = i as f32 / segs as f32;
                    let wave = ((t * (5.0 + wind * 6.0)) - u0 * 5.0 + fx * 9.0).sin()
                        * 5.0
                        * u0
                        * (0.6 + wind);
                    draw_texture_ex(
                        ft,
                        pole.x + u0 * fw,
                        pole.y - 46.0 + wave,
                        WHITE,
                        DrawTextureParams {
                            dest_size: Some(vec2(fw / segs as f32 + 0.8, fh)),
                            source: Some(Rect::new(
                                u0 * ft.width(),
                                0.0,
                                ft.width() / segs as f32,
                                ft.height(),
                            )),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        draw_texture_ex(
            tex,
            x + sh,
            y,
            col,
            DrawTextureParams {
                dest_size: Some(vec2(cw, ch)),
                ..Default::default()
            },
        );
        let k = cw / tex.width();
        // pennants on the five tower tips (castle_flag cycle, 7 fps, faster in
        // wind), laid over the painted flags at the same size
        if !w.kz_egg {
            let wind = (w.wind.abs() / 200.0).min(1.5);
            for (i, (fx, fy)) in [(93.0, 101.0), (171.0, 62.0), (289.0, 30.0), (396.0, 57.0), (493.0, 94.0)]
                .iter()
                .enumerate()
            {
                sprite(
                    a,
                    r,
                    "env_anim",
                    &env_frame("castle_flag", t, 7.0 * (1.0 + wind * 0.6), i as f32 * 0.37),
                    vec2(x + sh + fx * k, y + fy * k),
                    &Sprite {
                        scale: 0.165 * k,
                        color: col,
                        ..Default::default()
                    },
                );
            }
        }
        // lit windows breathing slowly (castle_window cycle, 2 fps)
        for (i, (wx, wy, sc)) in [(287.0, 132.0, 0.122), (165.0, 155.0, 0.066), (398.0, 150.0, 0.066)]
            .iter()
            .enumerate()
        {
            sprite(
                a,
                r,
                "env_anim",
                &env_frame("castle_window", t, 2.0, i as f32 * 0.4),
                vec2(x + sh + wx * k, y + wy * k),
                &Sprite {
                    scale: *sc * k,
                    color: col,
                    ..Default::default()
                },
            );
        }
        // damage smoke
        let dmg = 1.0 - w.castle_hp / w.bal.castle.max_hp;
        if dmg > 0.4 {
            for i in 0..3 {
                let ph = (t * 0.6 + i as f32 * 0.33).fract();
                glow(
                    a,
                    vec2(x + cw * (0.3 + i as f32 * 0.2), y + 40.0 - ph * 120.0),
                    40.0 + ph * 40.0,
                    with_alpha(Color::new(0.3, 0.3, 0.32, 1.0), (1.0 - ph) * 0.5 * dmg),
                );
            }
        }
    }
}

/// «Қарағанды · 1934» signpost by the castle (easter egg trigger).
fn draw_sign(ctx: &Ctx, w: &World, t: f32) {
    let a = &ctx.assets;
    let g = w.ground();
    let x = w.sign_x();
    draw_rectangle(x - 4.0, g - 92.0, 8.0, 96.0, palette::INK);
    draw_rectangle(
        x - 2.0,
        g - 92.0,
        4.0,
        96.0,
        Color::new(0.45, 0.3, 0.2, 1.0),
    );
    let r = Rect::new(x - 86.0, g - 128.0, 172.0, 44.0);
    crate::ui::plaque(a, r, 1.0);
    let label = ctx.tr("sign");
    ui::text(
        a,
        &label,
        x,
        g - 98.0,
        &TextStyle::body(17.0, palette::OLD_SNOW)
            .center()
            .outlined(1.2),
    );
    // snow cap
    draw_ellipse(x, g - 128.0, 90.0, 8.0, 0.0, palette::OLD_SNOW);
    let near = w.players.iter().any(|p| (p.body.pos.x - x).abs() < 70.0);
    if near && !w.kz_egg && w.outcome.is_none() {
        let (k, loc) = ctx.input.label(Action::Collect);
        let k = if loc { ctx.tr(k) } else { k.to_string() };
        let bob = (t * 4.0).sin() * 3.0;
        ui::text(
            a,
            &format!("[{k}] ?"),
            x,
            g - 142.0 + bob,
            &TextStyle::body(18.0, palette::OLD_GOLD)
                .center()
                .outlined(1.5),
        );
    }
}

/// Golden baursak (Kazakh fried dough) pickup, drawn in ink.
fn draw_baursak(p: Vec2, rot: f32) {
    let c = Color::new(0.86, 0.6, 0.28, 1.0);
    let hi = Color::new(0.98, 0.82, 0.48, 1.0);
    let s = 20.0;
    let pts = [
        vec2(-1.0, -0.8),
        vec2(1.0, -0.9),
        vec2(1.1, 0.8),
        vec2(-0.9, 0.9),
    ];
    let rp: Vec<Vec2> = pts
        .iter()
        .map(|q| p + Vec2::from_angle(rot).rotate(*q * s))
        .collect();
    for q in &rp {
        draw_circle(q.x, q.y, s * 0.75 + 3.0, palette::INK);
    }
    draw_circle(p.x, p.y, s * 1.2 + 3.0, palette::INK);
    for q in &rp {
        draw_circle(q.x, q.y, s * 0.75, c);
    }
    draw_circle(p.x, p.y, s * 1.2, c);
    draw_circle(p.x - s * 0.4, p.y - s * 0.45, s * 0.35, hi);
}

fn draw_toys(a: &Assets, w: &World, t: f32) {
    let g = w.ground();
    for toy in &w.toys {
        let thaw = toy.thaw;
        let ice = Color::new(0.72, 0.86, 1.0, 1.0);
        let hop = if thaw > 0.95 {
            ((toy.hop * 5.0).sin().abs()) * 24.0
        } else {
            0.0
        };
        let sp = Sprite {
            scale: 0.42,
            mix: Some(with_alpha(ice, (1.0 - thaw) * 0.7)),
            rot: if thaw > 0.95 {
                (toy.hop * 5.0).cos() * 0.1
            } else {
                0.0
            },
            ..Default::default()
        };
        let _ = t;
        if let Some((tex, f)) = a.frame("hero", "front") {
            let _ = tex;
            let _ = f;
        }
        sprite_mix(a, "hero", "front", vec2(toy.x, g - hop), &sp);
    }
}

/// Mix-tinted sprite without needing the renderer (falls back to color tint).
fn sprite_mix(a: &Assets, atlas: &str, frame: &str, pos: Vec2, sp: &Sprite) {
    if let Some((tex, f)) = a.frame(atlas, frame) {
        let mut s = *sp;
        if let Some(m) = sp.mix {
            s.color = lerp_color(WHITE, Color::new(m.r, m.g, m.b, 1.0), m.a);
            s.mix = None;
        }
        draw_frame(tex, &f, pos, &s);
    }
}

fn draw_structure(a: &Assets, r: &Renderer, s: &crate::building::Structure, g: f32, t: f32) {
    if !s.alive {
        return;
    }
    let pop = (s.build_t * 4.0).min(1.0);
    let ease = 1.0 - (1.0 - pop).powi(3) + (pop * std::f32::consts::PI).sin() * 0.15;
    let sh = (t * 50.0).sin() * 4.0 * s.shake;
    let base = match s.kind {
        BuildKind::Wall => 0.55,
        BuildKind::Tower => 0.9,
        BuildKind::Snowman => 0.75,
    };
    let melt = s.melt;
    let punch = if s.punch_t > 0.0 { 0.15 } else { 0.0 };
    let sp = Sprite {
        scale: base * ease,
        sx: 1.0 + melt * 0.18 + punch,
        sy: 1.0 - melt * 0.45 - punch * 0.5,
        flip: s.kind == BuildKind::Snowman && s.facing < 0.0,
        mix: if s.flash > 0.0 {
            Some(Color::new(1.0, 1.0, 1.0, s.flash * 0.6))
        } else if melt > 0.05 {
            Some(Color::new(0.6, 0.75, 0.9, melt * 0.35))
        } else {
            None
        },
        ..Default::default()
    };
    sprite(
        a,
        r,
        "snow",
        s.frame(),
        vec2(s.pos_x() + sh, g + 8.0 + s.hop_y),
        &sp,
    );
}

fn draw_build_preview(a: &Assets, r: &Renderer, w: &World, pi: usize, t: f32) {
    let p = &w.players[pi];
    if !p.alive()
        || !p.body.on_ground
        || w.outcome.is_some()
        || w.in_ult(pi)
        || p.state != PState::Normal
        || p.pushing.is_some()
    {
        return;
    }
    let kind = p.selected;
    let x = w.build_target_x(pi);
    let ok = w.can_build_at(pi, kind, x);
    let afford = p.snow >= w.build_cost(kind);
    let g = w.ground();
    let frame = match kind {
        BuildKind::Wall => "wall_full",
        BuildKind::Tower => "tower_full",
        BuildKind::Snowman => "snowman",
    };
    let base = match kind {
        BuildKind::Wall => 0.55,
        BuildKind::Tower => 0.9,
        BuildKind::Snowman => 0.75,
    };
    let good = ok && afford;
    let col = if good {
        Color::new(0.75, 1.0, 0.8, 0.55)
    } else {
        Color::new(1.0, 0.45, 0.45, 0.5)
    };
    let alpha = 0.22 + 0.08 * (t * 5.0).sin();
    if let Some((tex, f)) = a.frame("snow", frame) {
        draw_frame(
            tex,
            &f,
            vec2(x, g + 8.0),
            &Sprite {
                scale: base,
                color: with_alpha(
                    lerp_color(WHITE, col, 0.6),
                    alpha + if good { 0.12 } else { 0.0 },
                ),
                ..Default::default()
            },
        );
    }
    // inked corner brackets
    let wdt = match kind {
        BuildKind::Wall => 120.0,
        BuildKind::Tower => 100.0,
        BuildKind::Snowman => 80.0,
    };
    let c = with_alpha(
        if good {
            palette::INK
        } else {
            palette::RED_COAT
        },
        0.6,
    );
    for sx in [-1.0, 1.0] {
        let bx = x + sx * wdt * 0.5;
        draw_line(bx, g + 12.0, bx, g - 6.0, 3.0, c);
        draw_line(bx, g + 12.0, bx - sx * 14.0, g + 12.0, 3.0, c);
    }
    let _ = r;
}

fn draw_enemy(a: &Assets, r: &Renderer, e: &Enemy, clips: &crate::animation::ClipLibrary, t: f32) {
    let base = match e.kind {
        EnemyKind::Swordsman => "sword_a",
        EnemyKind::Runner => "run",
        EnemyKind::Firebug => "drum",
        EnemyKind::Musketeer => "shooter",
        EnemyKind::Cannoneer => "cannon",
        EnemyKind::Heavy => "key",
    };
    // walk cycle and attack poses come from the generated in-between frames
    let anim_frame = e.anim.frame_name(clips).map(|(_, f)| f.to_string());
    let frame: String = match e.state {
        _ if e.frozen > 0.0 || e.dying > 0.0 => format!("{base}_w0"),
        EState::Windup => format!("{base}_wind"),
        EState::Attack if e.kind == EnemyKind::Swordsman => "sword_b".to_string(),
        EState::Attack => format!("{base}_hit"),
        EState::Walk => anim_frame.unwrap_or_else(|| {
            format!(
                "{base}_w{}",
                ((e.phase * 2.0 / std::f32::consts::PI) as i32).rem_euclid(4)
            )
        }),
        _ => base.to_string(),
    };
    let frame = if a.frame("mice", &frame).is_some() {
        frame
    } else {
        base.to_string()
    };
    let frame = frame.as_str();
    let s = e.cfg.scale;
    let mut pos = e.pos;
    let mut rot = 0.0;
    let sx = 1.0;
    let sy = 1.0;
    match e.state {
        EState::Windup => {
            rot = 0.05 * (e.state_t / e.kind.windup()).min(1.0);
            pos.x += 4.0 * (e.state_t * 40.0).sin();
        }
        EState::Attack => {
            rot = -0.05;
            pos.x -= 10.0;
        }
        EState::Slip => {
            rot = (e.state_t * 18.0).sin() * 0.45;
            pos.y -= (e.state_t * 9.0).sin().abs() * 16.0;
        }
        _ => {}
    }
    if e.frozen > 0.0 {
        pos.x += (t * 60.0).sin() * 1.2;
    }
    let (qx, qy) = e.squash.scale();
    let mut color = WHITE;
    if e.dying > 0.0 {
        rot = e.death_rot;
        color = with_alpha(WHITE, (1.2 - e.dying).clamp(0.0, 1.0));
    }
    let mix = if e.frozen > 0.0 {
        Some(Color::new(0.72, 0.88, 1.0, 0.62))
    } else if e.flash > 0.0 {
        Some(Color::new(1.0, 1.0, 1.0, e.flash * 0.85))
    } else if e.state == EState::Windup {
        Some(Color::new(1.0, 0.25, 0.2, 0.25 + 0.2 * (t * 20.0).sin()))
    } else if e.chill > 0.0 {
        Some(Color::new(0.72, 0.88, 1.0, e.chill * 0.5))
    } else {
        None
    };
    // shadow
    if e.dying <= 0.0 {
        draw_ellipse(
            e.pos.x,
            e.pos.y + 4.0,
            34.0 * s,
            7.0,
            0.0,
            with_alpha(palette::WINTER_NIGHT, 0.25),
        );
    }
    // heavy: wind-up key turning on his back
    if e.kind == EnemyKind::Heavy && e.dying <= 0.0 {
        let spin = if e.frozen > 0.0 { 0.0 } else { t * 4.0 };
        sprite(
            a,
            r,
            "ui",
            "key",
            pos + vec2(34.0 * s, -70.0 * s),
            &Sprite {
                scale: 0.45 * s,
                sx: spin.cos().abs().max(0.2),
                ..Default::default()
            },
        );
    }
    let sp = Sprite {
        scale: s,
        sx: sx * qx,
        sy: sy * qy,
        flip: true,
        rot: -rot,
        color,
        mix,
        ..Default::default()
    };
    sprite(a, r, "mice", frame, pos, &sp);
    // firebug: lit fuse on the bomb
    if e.kind == EnemyKind::Firebug && e.dying <= 0.0 && e.frozen <= 0.0 {
        let fp = pos + vec2(-8.0 * s, -86.0 * s);
        glow(
            a,
            fp,
            26.0 + (t * 30.0).sin() * 4.0,
            with_alpha(Color::new(1.0, 0.6, 0.2, 1.0), 0.7),
        );
        sprite(
            a,
            r,
            "fx",
            "flame",
            fp,
            &Sprite {
                scale: 0.35 + (t * 25.0).sin() * 0.05,
                ..Default::default()
            },
        );
    }
    if e.frozen > 0.0 {
        sprite(
            a,
            r,
            "fx",
            "ice_shards",
            e.pos - vec2(0.0, 30.0 * s),
            &Sprite {
                scale: 0.5 * s,
                rot: 0.3,
                color: with_alpha(WHITE, 0.8),
                ..Default::default()
            },
        );
        sprite(
            a,
            r,
            "fx",
            "u_ice_star",
            e.pos - vec2(-20.0 * s, 85.0 * s),
            &Sprite {
                scale: 0.18,
                rot: t,
                ..Default::default()
            },
        );
    }
    // telegraph "!"
    if e.state == EState::Windup {
        let top = e.pos - vec2(0.0, 120.0 * s + 10.0);
        draw_circle(top.x, top.y, 15.0, palette::INK);
        draw_circle(top.x, top.y, 12.0, palette::RED_COAT);
        draw_rectangle(top.x - 2.5, top.y - 8.0, 5.0, 10.0, palette::OLD_SNOW);
        draw_circle(top.x, top.y + 6.0, 2.6, palette::OLD_SNOW);
    }
    // health pip for tough mice
    if e.max_hp > 6.0 && e.hp < e.max_hp && e.dying <= 0.0 {
        let wdt = 60.0 * s;
        let y = e.pos.y - 118.0 * s;
        draw_rectangle(
            e.pos.x - wdt * 0.5 - 2.0,
            y - 2.0,
            wdt + 4.0,
            8.0,
            palette::INK,
        );
        draw_rectangle(
            e.pos.x - wdt * 0.5,
            y,
            wdt * (e.hp / e.max_hp).max(0.0),
            4.0,
            palette::RED_COAT,
        );
    }
}

/// Select a drawn frame without stretching the character or moving its foot pivot.
fn guest_animation(p: &crate::player::Player, clips: &crate::animation::ClipLibrary, name: &str) -> String {
    let phase = (p.anim.progress(clips).clamp(0.0, 0.999) * 4.0) as usize;
    let index = match p.anim.clip.as_str() {
        "hero_run" => 4 + phase,
        "hero_shoot" | "hero_slash" => 8 + phase,
        "hero_jump" => 12,
        "hero_fall" | "hero_hurt" | "hero_stun" => 13,
        "hero_collect" | "hero_build" | "hero_roll" | "hero_slide" | "hero_land" => 14,
        "hero_death" => 15,
        _ => phase,
    };
    format!("{}_{}", name, index)
}

fn guest_frame(character: u8) -> Option<&'static str> {
    match character {
        1 => Some("santa"),
        2 => Some("marie"),
        3 => Some("cadet"),
        _ => None,
    }
}

/// Colour that tells the heroes apart in co-op (gold for player one, ice blue
/// for player two).
pub fn player_color(pi: usize) -> Color {
    if pi == 0 {
        palette::OLD_GOLD
    } else {
        Color::new(0.55, 0.8, 1.0, 1.0)
    }
}

fn draw_player(a: &Assets, r: &Renderer, w: &World, pi: usize, t: f32, ai_label: &str) {
    let p = &w.players[pi];
    let character = p.character;
    let g = w.ground();
    // shadow
    let ground_y = if let Some(i) = p.body.platform {
        w.platforms[i].y
    } else {
        g
    };
    let h = (ground_y - p.body.pos.y).max(0.0);
    let sh = (1.0 - h / 400.0).clamp(0.3, 1.0);
    draw_ellipse(
        p.body.pos.x,
        if p.body.on_ground {
            p.body.pos.y + 4.0
        } else {
            g + 4.0
        },
        44.0 * sh,
        9.0 * sh,
        0.0,
        with_alpha(palette::WINTER_NIGHT, 0.3 * sh),
    );
    let flip = p.facing < 0.0;
    let guest = guest_frame(character);
    if w.in_ult(pi) {
        if let Some((atlas, frame)) = w.ult.anim.frame_name(&w.clips) {
            let mut sp = Sprite {
                scale: HERO_SCALE,
                flip,
                ..Default::default()
            };
            if let Some(name) = guest {
                let frame = format!("{}_{}", name, 8 + ((t * 12.0) as usize % 4));
                glow(a, p.body.pos - vec2(0.0, 90.0), 120.0, with_alpha(Color::new(0.7, 0.9, 1.0, 1.0), 0.45));
                sprite(a, r, "guests", &frame, p.body.pos, &sp);
            } else {
                sprite(a, r, atlas, frame, p.body.pos, &sp);
            }
        }
        draw_player_marker(a, w, pi, t, ai_label);
        return;
    }
    let blink =
        p.invuln > 0.0 && p.state != PState::Slide && p.alive() && ((t * 16.0) as i32) % 2 == 0;
    let alpha = if blink { 0.45 } else { 1.0 };
    let (qx, qy) = p.squash.scale();
    let mut rot = 0.0;
    if !p.body.on_ground && p.state == PState::Normal {
        rot = (p.body.vel.x * 0.0003).clamp(-0.12, 0.12) * if flip { -1.0 } else { 1.0 };
    }
    let breathe = if p.state == PState::Normal && p.body.vel.x.abs() < 20.0 && p.body.on_ground {
        1.0 + (t * 2.2).sin() * 0.012
    } else {
        1.0
    };
    let recoil = p.recoil_kick * 6.0 * -p.facing;
    let mix = if p.flash > 0.0 {
        Some(Color::new(1.0, 1.0, 1.0, p.flash * 0.9))
    } else if p.state == PState::Stun {
        Some(Color::new(0.7, 0.85, 1.0, 0.25))
    } else {
        None
    };
    let sp = Sprite {
        scale: HERO_SCALE,
        sx: qx,
        sy: qy * breathe,
        flip,
        rot,
        color: with_alpha(WHITE, alpha),
        mix,
        sway: if rot == 0.0 {
            p.hat.pos.clamp(-12.0, 12.0)
        } else {
            0.0
        },
        ..Default::default()
    };
    if let Some(name) = guest {
        let frame = guest_animation(p, &w.clips, name);
        let mut skin = sp;
        skin.rot = 0.0;
        skin.sx = 1.0;
        skin.sy = 1.0;
        skin.sway = 0.0;
        sprite(a, r, "guests", &frame, p.body.pos, &skin);
        if p.state == PState::Slash && p.anim.progress(&w.clips) > 0.25 && p.anim.progress(&w.clips) < 0.7 {
            // a sabre smear so the guest's strike reads clearly
            sprite(
                a,
                r,
                "fx",
                "slash",
                p.body.pos + vec2(p.facing * 85.0, -80.0),
                &Sprite {
                    scale: 0.75,
                    flip,
                    color: with_alpha(WHITE, 0.85),
                    ..Default::default()
                },
            );
        }
    } else {
        if let Some((atlas, frame, k)) = p.anim.prev_frame_name(&w.clips) {
            if k > 0.05 && mix.is_none() {
                let mut s2 = sp;
                s2.color = with_alpha(WHITE, alpha * k * 0.6);
                sprite(a, r, atlas, frame, p.body.pos + vec2(recoil, 0.0), &s2);
            }
        }
        if let Some((atlas, frame)) = p.anim.frame_name(&w.clips) {
            sprite(a, r, atlas, frame, p.body.pos + vec2(recoil, 0.0), &sp);
        }
    }
    if p.state == PState::Stun {
        for k in 0..3 {
            let ang = t * 5.0 + k as f32 * 2.1;
            let c = p.body.pos - vec2(0.0, 150.0) + vec2(ang.cos() * 40.0, ang.sin() * 10.0);
            sprite(
                a,
                r,
                "fx",
                "u_ice_star",
                c,
                &Sprite {
                    scale: 0.14,
                    rot: ang,
                    ..Default::default()
                },
            );
        }
    }
    if p.collecting {
        sprite(
            a,
            r,
            "ui",
            "shovel",
            p.body.pos + vec2(p.facing * 48.0, -40.0),
            &Sprite {
                scale: 0.5,
                rot: (t * 14.0).sin() * 0.4 * p.facing,
                flip,
                ..Default::default()
            },
        );
    }
    draw_player_marker(a, w, pi, t, ai_label);
}

/// Co-op: a coloured tag over each hero ("1", "2" or "AI") and, for a downed
/// hero, the revive ring that fills while a teammate stands close.
fn draw_player_marker(a: &Assets, w: &World, pi: usize, t: f32, ai_label: &str) {
    if w.players.len() < 2 || w.outcome == Some(Outcome::Victory) {
        return;
    }
    let p = &w.players[pi];
    let col = player_color(pi);
    let top = p.body.pos - vec2(0.0, 206.0 + (t * 3.0 + pi as f32).sin() * 4.0);
    let label = if p.ai {
        ai_label
    } else if pi == 0 {
        "P1"
    } else {
        "P2"
    };
    draw_triangle(
        top + vec2(-16.0, -2.0),
        top + vec2(16.0, -2.0),
        top + vec2(0.0, 18.0),
        palette::INK,
    );
    draw_triangle(
        top + vec2(-11.0, 0.0),
        top + vec2(11.0, 0.0),
        top + vec2(0.0, 12.0),
        col,
    );
    ui::text(
        a,
        label,
        top.x,
        top.y - 8.0,
        &TextStyle::body(30.0, col).center().outlined(1.8),
    );
    if !p.alive() && w.outcome.is_none() {
        let c = p.body.pos - vec2(0.0, 60.0);
        let k = (p.revive_t / crate::player::REVIVE_TIME).clamp(0.0, 1.0);
        let left = (crate::player::RESPAWN_TIME - p.state_t).max(0.0);
        draw_circle_lines(c.x, c.y, 46.0, 4.0, with_alpha(palette::INK, 0.6));
        if k > 0.0 {
            draw_arc(c.x, c.y, 32, 46.0, -90.0, 7.0, 360.0 * k, col);
        }
        ui::text(
            a,
            &format!("{:.0}", left.ceil()),
            c.x,
            c.y + 10.0,
            &TextStyle::body(26.0, palette::OLD_SNOW).center().outlined(2.0),
        );
    }
}

fn draw_projectiles(a: &Assets, r: &Renderer, w: &World, t: f32) {
    for p in &w.projectiles {
        let ang = p.vel.y.atan2(p.vel.x);
        match p.kind {
            ProjKind::Snowball | ProjKind::TowerBall => {
                sprite(
                    a,
                    r,
                    "snow",
                    "ball_small",
                    p.pos,
                    &Sprite {
                        scale: 1.0,
                        rot: p.rot,
                        ..Default::default()
                    },
                );
            }
            ProjKind::UltBall(s) => {
                sprite(
                    a,
                    r,
                    "fx",
                    "u_projectile",
                    p.pos,
                    &Sprite {
                        scale: 0.22 + 0.28 * s,
                        rot: ang,
                        ..Default::default()
                    },
                );
            }
            ProjKind::Bullet => {
                sprite(
                    a,
                    r,
                    "fx",
                    "cannonball",
                    p.pos,
                    &Sprite {
                        scale: 0.28,
                        ..Default::default()
                    },
                );
            }
            ProjKind::FireBomb => {
                sprite(
                    a,
                    r,
                    "env_anim",
                    &env_frame("powder_drift", t, 7.0, p.rot),
                    p.pos - vec2(0.0, 16.0),
                    &Sprite {
                        scale: 0.3,
                        ..Default::default()
                    },
                );
                sprite(
                    a,
                    r,
                    "fx",
                    "cannonball",
                    p.pos,
                    &Sprite {
                        scale: 0.45,
                        rot: p.rot,
                        ..Default::default()
                    },
                );
                glow(
                    a,
                    p.pos - vec2(0.0, 12.0),
                    22.0,
                    with_alpha(Color::new(1.0, 0.6, 0.2, 1.0), 0.8),
                );
            }
            ProjKind::Cannonball => {
                sprite(
                    a,
                    r,
                    "fx",
                    "cannonball",
                    p.pos,
                    &Sprite {
                        scale: 0.62,
                        rot: p.rot,
                        ..Default::default()
                    },
                );
            }
            ProjKind::BossFire => {
                glow(
                    a,
                    p.pos,
                    60.0,
                    with_alpha(Color::new(1.0, 0.5, 0.15, 1.0), 0.7),
                );
                sprite(
                    a,
                    r,
                    "fx",
                    "flame",
                    p.pos,
                    &Sprite {
                        scale: 1.0 + (t * 20.0).sin() * 0.1,
                        rot: ang + std::f32::consts::FRAC_PI_2 * -1.0,
                        ..Default::default()
                    },
                );
            }
            ProjKind::BossIce => {
                sprite(
                    a,
                    r,
                    "fx",
                    "icicle",
                    p.pos,
                    &Sprite {
                        scale: 0.42,
                        rot: ang - std::f32::consts::FRAC_PI_2,
                        ..Default::default()
                    },
                );
            }
        }
    }
}

fn draw_ult(a: &Assets, r: &Renderer, w: &World, t: f32) {
    let g = w.ground();
    let u = &w.ult;
    if u.active
        && matches!(
            u.phase,
            crate::ultimate::UltPhase::Windup | crate::ultimate::UltPhase::Barrage
        )
    {
        let c = w.players[u.owner.min(w.players.len() - 1)].body.pos - vec2(0.0, 80.0);
        let grow = (u.t * 2.0).min(1.0);
        sprite(
            a,
            r,
            "fx",
            "u_vortex",
            c,
            &Sprite {
                scale: 1.6 * grow,
                rot: -u.vortex * 6.0,
                color: with_alpha(WHITE, 0.55),
                ..Default::default()
            },
        );
        sprite(
            a,
            r,
            "fx",
            "u_vortex",
            c,
            &Sprite {
                scale: 1.1 * grow,
                rot: u.vortex * 9.0,
                color: with_alpha(WHITE, 0.4),
                ..Default::default()
            },
        );
    }
    if let Some(gb) = &u.giant {
        let pos = vec2(gb.x, g - 115.0);
        sprite(
            a,
            r,
            "fx",
            "u_cloud",
            pos + vec2(-120.0, 60.0),
            &Sprite {
                scale: 1.2,
                color: with_alpha(WHITE, 0.7),
                ..Default::default()
            },
        );
        sprite(
            a,
            r,
            "fx",
            "giant_ball",
            pos,
            &Sprite {
                scale: 0.85,
                rot: gb.rot,
                ..Default::default()
            },
        );
    }
    if u.explosion_t > 0.0 {
        let k = 1.0 - u.explosion_t / 0.9;
        let x = u.explosion_x;
        let frame = if k < 0.45 { "burst" } else { "spike_burst" };
        sprite(
            a,
            r,
            "fx",
            frame,
            vec2(x, g + 10.0),
            &Sprite {
                scale: 1.2 + k * 0.6,
                color: with_alpha(WHITE, (1.0 - k).min(1.0) * 1.3),
                ..Default::default()
            },
        );
        glow(
            a,
            vec2(x, g - 100.0),
            300.0 * (0.5 + k),
            with_alpha(WHITE, (1.0 - k) * 0.6),
        );
    }
    let _ = t;
}

fn draw_hazards_back(_a: &Assets, r: &Renderer, w: &World, t: f32) {
    let g = w.ground();
    for h in &w.hazards {
        match h.kind {
            HazardKind::Icicle if h.t < h.warn + 0.4 => {
                let k = (h.t / h.warn).clamp(0.0, 1.0);
                draw_ellipse(
                    h.pos.x,
                    g + 4.0,
                    20.0 + 30.0 * k,
                    6.0 + 4.0 * k,
                    0.0,
                    with_alpha(palette::INK, 0.25 + 0.35 * k),
                );
                draw_ellipse_lines(
                    h.pos.x,
                    g + 4.0,
                    55.0,
                    11.0,
                    0.0,
                    3.0,
                    with_alpha(palette::RED_COAT, 0.4 + 0.4 * (t * 14.0).sin().abs()),
                );
            }
            HazardKind::LandingMark => {
                let k = (h.t / 1.4).clamp(0.0, 1.0);
                draw_ellipse(
                    h.pos.x,
                    g + 4.0,
                    60.0 + 80.0 * k,
                    10.0 + 8.0 * k,
                    0.0,
                    with_alpha(palette::INK, 0.2 + 0.3 * k),
                );
                draw_ellipse_lines(
                    h.pos.x,
                    g + 4.0,
                    150.0,
                    20.0,
                    0.0,
                    4.0,
                    with_alpha(palette::RED_COAT, 0.5 + 0.4 * (t * 12.0).sin().abs()),
                );
            }
            HazardKind::SpikeLine if h.t < h.warn => {
                // running crack
                let len = 260.0 * (h.t / h.warn);
                let mut x = h.pos.x;
                let mut y = g + 2.0;
                let steps = 10;
                for i in 0..steps {
                    let nx = x + h.dir * len / steps as f32;
                    let ny = g + 2.0 + if i % 2 == 0 { 5.0 } else { -3.0 };
                    draw_line(x, y, nx, ny, 3.0, palette::INK);
                    x = nx;
                    y = ny;
                }
            }
            _ => {}
        }
    }
    let _ = r;
}

fn draw_hazards_front(a: &Assets, r: &Renderer, w: &World, t: f32) {
    let g = w.ground();
    for h in &w.hazards {
        match h.kind {
            HazardKind::Icicle => {
                if h.t > h.warn && !h.hit {
                    let ft = h.t - h.warn;
                    let y = -60.0 + ft * ft * 2600.0;
                    sprite(
                        a,
                        r,
                        "fx",
                        "icicle",
                        vec2(h.pos.x, y.min(g - 40.0)),
                        &Sprite {
                            scale: 0.9,
                            ..Default::default()
                        },
                    );
                } else if h.t <= h.warn {
                    let shake = (t * 50.0).sin() * 3.0;
                    sprite(
                        a,
                        r,
                        "fx",
                        "icicle",
                        vec2(h.pos.x + shake, w.cam.center.y - 330.0),
                        &Sprite {
                            scale: 0.6,
                            ..Default::default()
                        },
                    );
                }
            }
            HazardKind::Shockwave => {
                if h.t > h.warn {
                    sprite(
                        a,
                        r,
                        "fx",
                        "u_impact",
                        vec2(h.pos.x, g + 6.0),
                        &Sprite {
                            scale: 0.9,
                            flip: h.dir < 0.0,
                            ..Default::default()
                        },
                    );
                }
            }
            HazardKind::SpikeLine => {
                if h.t > h.warn {
                    for k in 0..4 {
                        let x = h.pos.x - h.dir * k as f32 * 55.0;
                        let age = k as f32 * 0.12;
                        let sc = (0.9 - age).max(0.2);
                        sprite(
                            a,
                            r,
                            "fx",
                            "icicle",
                            vec2(x, g + 10.0),
                            &Sprite {
                                scale: sc,
                                rot: std::f32::consts::PI,
                                ..Default::default()
                            },
                        );
                    }
                }
            }
            HazardKind::Vortex => {
                let warm = (h.t / h.warn).min(1.0);
                sprite(
                    a,
                    r,
                    "fx",
                    "u_vortex",
                    h.pos,
                    &Sprite {
                        scale: 1.4 * warm,
                        rot: -t * 8.0,
                        color: with_alpha(WHITE, 0.85),
                        ..Default::default()
                    },
                );
                sprite(
                    a,
                    r,
                    "fx",
                    "u_vortex",
                    h.pos + vec2(0.0, -40.0),
                    &Sprite {
                        scale: 0.9 * warm,
                        rot: t * 11.0,
                        color: with_alpha(WHITE, 0.6),
                        ..Default::default()
                    },
                );
            }
            _ => {}
        }
    }
}

/// Ice flush with the snow: glossy sheet with soft snowy rims, depth tone,
/// cracks, a slow travelling sheen and warm lamp reflections. Melts into a
/// dark rippling puddle.
fn draw_ice(a: &Assets, z: &crate::snow::IceZone, g: f32, t: f32) {
    let (x0, x1) = (z.x0, z.x1);
    let w = x1 - x0;
    let frozen = (1.0 - z.water).clamp(0.0, 1.0);
    let y = g + 2.0;
    let hh = 9.0;
    let sheet = |inset: f32, dy: f32, h: f32, c: Color| {
        draw_rectangle(x0 + inset, y - h + dy, w - inset * 2.0, h * 2.0, c);
        draw_ellipse(x0 + inset, y + dy, h * 1.6, h, 0.0, c);
        draw_ellipse(x1 - inset, y + dy, h * 1.6, h, 0.0, c);
    };
    // thin ink rim, then surface and depth
    sheet(0.0, 0.0, hh + 1.5, with_alpha(palette::INK, 0.35));
    let ice = Color::new(0.74, 0.87, 0.96, 1.0);
    let water = Color::new(0.30, 0.42, 0.55, 1.0);
    sheet(0.0, 0.0, hh, lerp_color(water, ice, frozen));
    sheet(
        10.0,
        2.0,
        hh * 0.45,
        with_alpha(
            lerp_color(water, Color::new(0.52, 0.70, 0.86, 1.0), frozen),
            0.8,
        ),
    );
    if frozen > 0.3 {
        // deterministic cracks
        let mut seed = (x0 as u32).wrapping_mul(2654435761);
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 1000) as f32 / 1000.0
        };
        let n = (w / 70.0) as i32;
        for _ in 0..n {
            let cx = x0 + 20.0 + next() * (w - 40.0);
            let mut p = vec2(cx, y - hh * 0.6 + next() * hh * 1.2);
            for _ in 0..3 {
                let q = p + vec2(next() * 26.0 - 13.0, next() * 8.0 - 4.0);
                draw_line(
                    p.x,
                    p.y,
                    q.x,
                    q.y,
                    1.4,
                    with_alpha(Color::new(0.95, 0.98, 1.0, 1.0), 0.7 * frozen),
                );
                p = q;
            }
        }
        // travelling sheen
        let sx = x0 + ((t * 0.12 + x0 * 0.001).fract()) * (w + 120.0) - 60.0;
        for k in 0..3 {
            let xx = sx + k as f32 * 14.0;
            if xx > x0 + 6.0 && xx < x1 - 6.0 {
                draw_line(
                    xx - 8.0,
                    y + 5.0,
                    xx + 8.0,
                    y - 5.0,
                    3.0 - k as f32,
                    with_alpha(WHITE, 0.6 * frozen),
                );
            }
        }
        let gx = x0 + ((t * 0.3 + x0 * 0.01).fract()) * w;
        glow(a, vec2(gx, y - 2.0), 14.0, with_alpha(WHITE, 0.6 * frozen));
        // warm lamp reflections
        for lx in [640.0, 1330.0, 1880.0, 2520.0] {
            if lx > x0 && lx < x1 {
                draw_ellipse(
                    lx,
                    y,
                    26.0,
                    4.0,
                    0.0,
                    with_alpha(palette::WARM, 0.45 * frozen),
                );
            }
        }
    }
    if z.water > 0.05 {
        for k in 0..3 {
            let ph = (t * 0.8 + k as f32 * 0.33).fract();
            let cx = x0 + w * (0.25 + 0.25 * k as f32);
            draw_ellipse_lines(
                cx,
                y,
                10.0 + ph * 40.0,
                2.0 + ph * 5.0,
                0.0,
                1.5,
                with_alpha(WHITE, (1.0 - ph) * 0.5 * z.water),
            );
        }
    }
    // snow drifting onto both rims
    for (ex, dir) in [(x0, 1.0), (x1, -1.0)] {
        for k in 0..4 {
            let xx = ex + dir * k as f32 * 9.0;
            let r = 10.0 - k as f32 * 2.0;
            draw_circle(xx, y + 4.0, r, palette::OLD_SNOW);
        }
    }
}

/// A furry, tapering, snake-like neck from the cloak collar to an extra head,
/// finished with a small ermine ruff under the head.
fn draw_neck(base: Vec2, head: Vec2, grow: f32, curse: f32, t: f32, phase: f32) {
    let fur = lerp_color(Color::new(0.50, 0.47, 0.47, 1.0), palette::OLD_SNOW, curse);
    let belly = lerp_color(
        Color::new(0.72, 0.66, 0.62, 1.0),
        Color::new(1.0, 1.0, 1.0, 1.0),
        curse,
    );
    let d = head - base;
    let len = d.length().max(1.0);
    let n = vec2(-d.y, d.x) / len;
    // cubic curve: rises out of the collar, then bends toward the head (S shape)
    let c1 = base + vec2(0.0, -len * 0.45) + n * (len * 0.18 * (t * 1.3 + phase).sin());
    let c2 = head - d * 0.25 + n * (len * 0.22 * (t * 1.1 + phase + 1.5).cos());
    let pts: Vec<(Vec2, f32)> = (0..=18)
        .map(|i| {
            let k = i as f32 / 18.0;
            let u = 1.0 - k;
            let p = base * (u * u * u)
                + c1 * (3.0 * u * u * k)
                + c2 * (3.0 * u * k * k)
                + head * (k * k * k);
            let wig = (k * 9.0 - t * 4.0 + phase).sin() * 3.0 * k;
            let r = (24.0 - 9.0 * k) * grow * (1.0 + curse * 0.3);
            (p + n * wig, r)
        })
        .collect();
    for (p, r) in &pts {
        draw_circle(p.x, p.y, r + 3.5, palette::INK);
    }
    for (p, r) in &pts {
        draw_circle(p.x, p.y, *r, fur);
    }
    for (i, (p, r)) in pts.iter().enumerate() {
        draw_circle(p.x - n.x * r * 0.35, p.y - n.y * r * 0.35, r * 0.45, belly);
        // ink fur tufts along the outer edge
        if i % 3 == 1 {
            let o = *p + n * (*r * 0.95);
            draw_line(
                o.x,
                o.y,
                o.x + n.x * 6.0 - d.x / len * 5.0,
                o.y + n.y * 6.0 - d.y / len * 5.0,
                2.0,
                palette::INK,
            );
        }
    }
    // ermine ruff under the head
    let (hp, hr) = pts[pts.len() - 2];
    for k in 0..6 {
        let ang = k as f32 / 6.0 * std::f32::consts::TAU + t * 0.5;
        let q = hp + Vec2::from_angle(ang) * hr * 1.1;
        draw_circle(q.x, q.y, hr * 0.62 + 2.5, palette::INK);
        draw_circle(q.x, q.y, hr * 0.62, palette::OLD_SNOW);
        if k % 2 == 0 {
            draw_circle(q.x, q.y + 2.0, 2.6, palette::INK);
        }
    }
}

fn draw_boss(a: &Assets, r: &Renderer, b: &MouseKing, w: &World, t: f32) {
    if b.state == KState::Dead {
        return;
    }
    let g = w.ground();
    let flip = b.facing < 0.0;
    let curse = b.curse;
    let s = b.scale * (1.0 + curse * 0.35);
    let mut pos = b.pos;
    if b.state == KState::Dying {
        pos.x += (t * 50.0).sin() * 6.0;
    }
    if b.state == KState::SlashWindup {
        pos.x -= b.facing * (b.t * 30.0).min(20.0);
    }
    // shadow
    let hgt = g - b.pos.y;
    draw_ellipse(
        b.pos.x,
        g + 6.0,
        150.0 * s * (1.0 - hgt / 800.0),
        16.0,
        0.0,
        with_alpha(palette::INK, 0.3),
    );
    // necks and heads (behind the body)
    let draw_heads = |front: bool| {
        if b.phase < 2 && b.state != KState::Dying {
            return;
        }
        for (i, h) in b.heads.iter().enumerate() {
            if h.grow <= 0.01 {
                continue;
            }
            let is_front = i < 2;
            if is_front != front {
                continue;
            }
            let hp = b.head_pos(h);
            let neck = b.neck() + vec2(h.base.x * 0.18, 30.0);
            draw_neck(
                neck,
                hp + vec2(0.0, 34.0 * h.grow),
                h.grow,
                curse,
                t,
                h.phase,
            );
            let warn = h.windup > 0.0;
            let mix = if warn {
                Some(Color::new(
                    1.0,
                    if h.kind == 0 { 0.4 } else { 0.85 },
                    if h.kind == 0 { 0.2 } else { 1.0 },
                    0.35 + 0.3 * (t * 25.0).sin().abs(),
                ))
            } else if b.flash > 0.0 {
                Some(Color::new(1.0, 1.0, 1.0, b.flash * 0.7))
            } else if curse > 0.0 {
                Some(Color::new(0.93, 0.97, 1.0, curse * 0.55))
            } else {
                None
            };
            let name = format!("head{}", h.frame);
            let open = if warn {
                1.0 + 0.12 * (t * 30.0).sin()
            } else {
                1.0
            };
            sprite(
                a,
                r,
                "king",
                &name,
                hp + vec2(0.0, 60.0 * h.grow),
                &Sprite {
                    scale: 0.62 * h.grow * (1.0 + curse * 0.2) * open,
                    flip: hp.x < b.pos.x,
                    rot: (t * 2.0 + h.phase).sin() * 0.1,
                    mix,
                    ..Default::default()
                },
            );
            if warn {
                glow(
                    a,
                    hp + vec2(0.0, 40.0),
                    60.0,
                    with_alpha(
                        if h.kind == 0 {
                            Color::new(1.0, 0.5, 0.2, 1.0)
                        } else {
                            Color::new(0.7, 0.9, 1.0, 1.0)
                        },
                        0.6,
                    ),
                );
            }
        }
    };
    draw_heads(false);
    // body
    let (qx, qy) = b.squash.scale();
    let (atlas, frame) = b.anim.frame_name(&w.clips).unwrap_or(("king", "front"));
    let frame = if b.state == KState::SlashWindup {
        "walk"
    } else {
        frame
    };
    let mix = if b.flash > 0.0 {
        Some(Color::new(1.0, 1.0, 1.0, b.flash * 0.75))
    } else if b.freeze > 0.0 {
        Some(Color::new(0.72, 0.88, 1.0, 0.5))
    } else if curse > 0.0 {
        Some(Color::new(0.93, 0.97, 1.0, curse * 0.62))
    } else {
        None
    };
    let alpha = if b.state == KState::Dying {
        (1.0 - (b.death_t - 1.6).max(0.0)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let breathe = 1.0 + (t * 2.0).sin() * 0.015;
    let sp = Sprite {
        scale: s,
        sx: qx,
        sy: qy * breathe,
        flip,
        color: with_alpha(WHITE, alpha),
        mix,
        wave: (5.0 + b.vel.x.abs() * 0.03 + curse * 6.0, b.cape * 3.0),
        ..Default::default()
    };
    if curse > 0.05 {
        // snow-monster bulk behind
        for k in 0..4 {
            let ang = t * 0.8 + k as f32 * 1.6;
            sprite(
                a,
                r,
                "fx",
                "u_cloud",
                b.center() + vec2(ang.cos() * 110.0, ang.sin() * 70.0 - 40.0),
                &Sprite {
                    scale: 1.8 * curse,
                    rot: ang * 0.2,
                    color: with_alpha(WHITE, 0.75 * curse * alpha),
                    ..Default::default()
                },
            );
        }
    }
    sprite(a, r, atlas, frame, pos, &sp);
    if curse > 0.05 {
        sprite(
            a,
            r,
            "snow",
            "drift_large",
            vec2(b.pos.x, g + 14.0),
            &Sprite {
                scale: 1.6 * curse,
                color: with_alpha(WHITE, alpha),
                ..Default::default()
            },
        );
    }
    draw_heads(true);
    // slash telegraph: danger zone + glint
    if b.state == KState::SlashWindup {
        let reach = 330.0 * b.scale;
        let x0 = if b.facing > 0.0 {
            b.pos.x
        } else {
            b.pos.x - reach
        };
        let k = (b.t / 0.75).min(1.0);
        draw_rectangle(
            x0,
            g - 8.0,
            reach,
            14.0,
            with_alpha(palette::RED_COAT, 0.25 + 0.35 * k),
        );
        let glint = b.pos + vec2(b.facing * 60.0, -320.0 * b.scale);
        sprite(
            a,
            r,
            "fx",
            "u_ice_star",
            glint,
            &Sprite {
                scale: 0.2 + 0.25 * k,
                rot: t * 8.0,
                ..Default::default()
            },
        );
    }
    if b.breath > 0.0 {
        // blizzard breath streaks
        for k in 0..6 {
            let ph = (t * 1.8 + k as f32 * 0.17).fract();
            let x = b.pos.x - 200.0 - ph * 900.0;
            let y = g - 60.0 - k as f32 * 45.0;
            sprite(
                a,
                r,
                "fx",
                "wind",
                vec2(x, y),
                &Sprite {
                    scale: 1.2,
                    flip: true,
                    color: with_alpha(WHITE, (1.0 - ph) * 0.7),
                    ..Default::default()
                },
            );
        }
    }
}
