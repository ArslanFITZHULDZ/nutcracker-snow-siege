//! Main loop and scene manager: staged loading, title card (audio unlock),
//! scenes with iris transitions, adaptive quality, pause on focus loss and
//! the portrait-orientation prompt.

use crate::animation::ClipLibrary;
use crate::assets::{Assets, Loader, FONT_BODY, FONT_TITLE};
use crate::audio::Audio;
use crate::config::{Balance, DEFAULT_BALANCE};
use crate::input::Input;
use crate::localization::{Lang, Strings};
use crate::platform;
use crate::rendering::{palette, Renderer, VH, VW};
use crate::scenes::{
    gameplay::GameplayScene, menu::MenuScene, preview::PreviewScene, Scene, SceneCmd,
};
use crate::settings::{Quality, Records, Settings};
use crate::ui;
use macroquad::prelude::*;
use std::rc::Rc;

pub struct Ctx {
    pub assets: Assets,
    pub renderer: Renderer,
    pub input: Input,
    pub audio: Audio,
    pub strings: Strings,
    pub settings: Settings,
    pub records: Records,
    pub clips: Rc<ClipLibrary>,
    pub balance: Balance,
    pub time: f32,
    pub dt: f32,
    pub fps: f32,
    pub quality: QualityState,
    pub loader: Loader,
    pub hidden: bool,
}

/// Effective quality levels (presets + dynamic resolution).
pub struct QualityState {
    pub preset: Quality,
    pub level: u8,
    pub render_scale: f32,
    pub particles: usize,
    pub flakes: usize,
    slow_t: f32,
    fast_t: f32,
    frame_avg: f32,
}

impl QualityState {
    pub fn new(preset: Quality, touch: bool) -> QualityState {
        let level = match preset {
            Quality::Low => 0,
            Quality::Medium => 1,
            Quality::High => 2,
            Quality::Auto => {
                if touch {
                    1
                } else {
                    2
                }
            }
        };
        let mut q = QualityState {
            preset,
            level,
            render_scale: 1.0,
            particles: 600,
            flakes: 300,
            slow_t: 0.0,
            fast_t: 0.0,
            frame_avg: 1.0 / 60.0,
        };
        q.apply_level();
        q
    }

    fn apply_level(&mut self) {
        let (scale, parts, flakes) = match self.level {
            0 => (0.6, 280, 110),
            1 => (0.8, 600, 260),
            _ => (1.0, 1000, 420),
        };
        self.render_scale = scale;
        self.particles = parts;
        self.flakes = flakes;
    }

    pub fn set_preset(&mut self, p: Quality, touch: bool) {
        *self = QualityState::new(p, touch);
    }

    /// Dynamic resolution: drop the canvas resolution when frames are slow.
    pub fn update(&mut self, dt: f32) {
        self.frame_avg += (dt - self.frame_avg) * 0.05;
        let fps = 1.0 / self.frame_avg.max(1e-4);
        if fps < 48.0 {
            self.slow_t += dt;
            self.fast_t = 0.0;
        } else if fps > 58.0 {
            self.fast_t += dt;
            self.slow_t = 0.0;
        } else {
            self.slow_t = 0.0;
            self.fast_t = 0.0;
        }
        if self.slow_t > 2.0 {
            self.slow_t = 0.0;
            if self.render_scale > 0.56 {
                self.render_scale = (self.render_scale - 0.1).max(0.55);
            } else if self.preset == Quality::Auto && self.level > 0 {
                self.level -= 1;
                let rs = self.render_scale;
                self.apply_level();
                self.render_scale = rs;
            }
        }
        if self.fast_t > 6.0 {
            self.fast_t = 0.0;
            let max = match self.level {
                0 => 0.75,
                1 => 0.9,
                _ => {
                    if screen_height() >= 1000.0 {
                        1.5
                    } else {
                        1.0
                    }
                }
            };
            if self.render_scale < max {
                self.render_scale = (self.render_scale + 0.1).min(max);
            }
        }
    }

    pub fn post(&self) -> bool {
        self.level >= 1
    }
}

impl Ctx {
    pub fn lang(&self) -> Lang {
        self.settings.lang()
    }
    pub fn tr(&self, key: &str) -> String {
        self.strings.get(self.lang(), key).to_string()
    }
    pub fn click(&mut self) {
        self.audio.sfx(&self.assets, "click", 0.7);
    }
    pub fn apply_settings(&mut self) {
        self.audio.music_volume = self.settings.music;
        self.audio.sfx_volume = self.settings.sfx;
        self.input.layout(self.settings.touch_size);
    }
}

pub async fn run() {
    // ---------------------------------------------------------------- boot
    let settings = Settings::load();
    let records = Records::load();
    let balance = Balance::parse(DEFAULT_BALANCE).unwrap_or_else(|e| panic!("{e}"));
    let clips = Rc::new(ClipLibrary::load_default());
    let strings = Strings::load_default();
    let mut assets = Assets::new();
    // fonts first so the loading screen can speak every language
    assets.title_font = load_ttf_font(&format!("assets/{FONT_TITLE}")).await.ok();
    assets.body_font = load_ttf_font(&format!("assets/{FONT_BODY}")).await.ok();
    let input = Input::new();
    let touch = input.touch_enabled;
    let quality = QualityState::new(settings.quality(), touch);
    let mut ctx = Ctx {
        assets,
        renderer: Renderer::new(),
        audio: Audio::new(settings.music, settings.sfx),
        input,
        strings,
        settings,
        records,
        clips,
        balance,
        time: 0.0,
        dt: 0.0,
        fps: 60.0,
        quality,
        loader: Loader::new(5),
        hidden: false,
    };
    ctx.apply_settings();
    if !cfg!(target_arch = "wasm32") && std::env::var("SNOW_SIEGE_NOMIX").is_ok() {
        ctx.renderer.mix = None;
    }
    // the HTML loading overlay stays up until the watercolour backdrop is in,
    // so the hand-over to the in-game loading card shows no flat frame
    let mut overlay_up = true;

    let mut scene: Option<Scene> = None;
    let mut title_tapped = false;
    // the HTML overlay fades out on its own: no iris on the very first card
    let mut iris_open = 1.0f32;
    let mut pending: Option<SceneCmd> = None;
    let mut fps_acc = 0.0;
    let mut fps_n = 0;
    let mut dev = crate::devtools::DevTools::from_env();
    if let Some(m) = crate::devtools::DevTools::players_mode() {
        ctx.settings.mode = m;
    }

    loop {
        let dt = get_frame_time().min(0.1) * dev.timescale;
        ctx.dt = dt;
        ctx.time += dt;
        fps_acc += dt;
        fps_n += 1;
        if fps_acc > 0.5 {
            ctx.fps = fps_n as f32 / fps_acc;
            fps_acc = 0.0;
            fps_n = 0;
        }
        ctx.loader.poll(&mut ctx.assets);
        if overlay_up
            && (ctx.assets.tex("environment/bg_far.png").is_some()
                || ctx.loader.stage_ready(1)
                || ctx.time > 6.0)
        {
            overlay_up = false;
            platform::loading_done();
        }
        ctx.quality.update(dt);
        ctx.renderer.prepare(ctx.quality.render_scale);
        ctx.renderer.post_enabled = ctx.quality.post();
        ctx.renderer.scratches = 0.0;
        ui::set_raster_scale(ctx.renderer.render_scale);
        ctx.input.update(&ctx.renderer.map.clone(), dt);
        if dev.active() {
            let ready = ctx.loader.stage_ready(1);
            dev.drive(&mut ctx.input, scene.as_mut(), ready, dt);
        }
        let visible = platform::page_visible();
        ctx.hidden = !visible;
        let portrait = ctx.input.touch_enabled && screen_height() > screen_width() * 1.05;

        ctx.renderer.begin_ui();
        ctx.renderer.clear(palette::WINTER_NIGHT);

        if scene.is_none() {
            // ------------------------------------------- loading / title card
            let ready = ctx.loader.stage_ready(1);
            draw_loading(&ctx, ready, title_tapped);
            if ready
                && !title_tapped
                && (ctx.input.any_pressed || !ctx.input.taps.is_empty())
                && !portrait
            {
                title_tapped = true;
                ctx.audio.unlocked = true;
                ctx.input.consume_all();
                scene = Some(Scene::Menu(MenuScene::new(&ctx)));
                iris_open = 0.0;
            }
        } else if let Some(s) = scene.as_mut() {
            let paused_by_system = portrait || !visible;
            let cmd = s.update(&mut ctx, paused_by_system);
            if pending.is_none() {
                if let Some(c) = cmd {
                    pending = Some(c);
                }
            }
            s.draw(&mut ctx);
        }

        // iris transitions between scenes
        if let Some(cmd) = &pending {
            iris_open = (iris_open - dt * 2.4).max(0.0);
            if iris_open <= 0.0 {
                let cmd = cmd.clone();
                pending = None;
                ctx.input.consume_all();
                scene = Some(match cmd {
                    SceneCmd::Menu => {
                        ctx.input.set_dual(false);
                        Scene::Menu(MenuScene::new(&ctx))
                    }
                    SceneCmd::Play { tutorial } => {
                        Scene::Gameplay(Box::new(GameplayScene::new(&mut ctx, tutorial)))
                    }
                    SceneCmd::Preview => {
                        ctx.input.set_dual(false);
                        Scene::Preview(PreviewScene::new())
                    }
                });
            }
        } else {
            iris_open = (iris_open + dt * 1.6).min(1.0);
        }
        ctx.renderer.begin_ui();
        let focus = match &scene {
            Some(Scene::Gameplay(g)) => g.iris_focus(),
            _ => vec2(VW * 0.5, VH * 0.5),
        };
        ui::iris(focus, iris_open);
        if ctx.settings.show_fps {
            ui::text(
                &ctx.assets,
                &format!("{:.0} fps  x{:.2}", ctx.fps, ctx.renderer.render_scale),
                10.0,
                712.0,
                &ui::TextStyle::body(16.0, palette::OLD_SNOW).outlined(1.0),
            );
        }
        // music follows the scene
        ctx.audio.music_volume = if visible { ctx.settings.music } else { 0.0 };
        let assets_ref = &ctx.assets;
        ctx.audio.update(assets_ref, dt);

        let t = ctx.time;
        let fx = ctx.settings.effects;
        ctx.renderer.present(t, fx);
        if portrait {
            draw_rotate_prompt(&ctx);
        }
        if platform::context_lost() {
            draw_rectangle(0.0, 0.0, screen_width(), screen_height(), palette::INK);
        }
        if dev.active() && dev.after_frame(dt) {
            break;
        }
        next_frame().await;
    }
}

fn draw_loading(ctx: &Ctx, ready: bool, _tapped: bool) {
    let a = &ctx.assets;
    let t = ctx.time;
    if let Some(bg) = a.tex("environment/bg_far.png") {
        draw_texture_ex(
            bg,
            -64.0,
            -80.0,
            Color::new(0.75, 0.78, 0.85, 1.0),
            DrawTextureParams {
                dest_size: Some(vec2(1408.0, 1408.0 * bg.height() / bg.width())),
                ..Default::default()
            },
        );
    }
    let title = ui::TextStyle::title(120.0);
    ui::text(
        a,
        &ctx.tr("title"),
        640.0,
        250.0 + (t * 1.5).sin() * 4.0,
        &title,
    );
    let mut sub = ui::TextStyle::title(64.0);
    sub.color = palette::OLD_SNOW;
    ui::text(a, &ctx.tr("title2"), 640.0, 340.0, &sub);
    // reel of film = progress
    let p = ctx.loader.progress();
    let w = 520.0;
    let x = 640.0 - w * 0.5;
    draw_rectangle(x - 4.0, 452.0, w + 8.0, 30.0, palette::INK);
    draw_rectangle(x, 456.0, w * p, 22.0, palette::OLD_GOLD);
    for i in 0..26 {
        let hx = x + 8.0 + i as f32 * 20.0;
        draw_rectangle(hx, 459.0, 8.0, 5.0, palette::INK);
        draw_rectangle(hx, 470.0, 8.0, 5.0, palette::INK);
    }
    // spinning reel
    let c = vec2(640.0, 560.0);
    draw_circle(c.x, c.y, 42.0, palette::INK);
    draw_circle(c.x, c.y, 36.0, palette::OLD_SNOW);
    for k in 0..5 {
        let ang = t * 3.0 + k as f32 * std::f32::consts::TAU / 5.0;
        draw_circle(
            c.x + ang.cos() * 20.0,
            c.y + ang.sin() * 20.0,
            8.0,
            palette::INK,
        );
    }
    draw_circle(c.x, c.y, 5.0, palette::RED_COAT);
    let msg = if ready {
        ctx.tr("tap_start")
    } else {
        format!("{}  {:.0}%", ctx.tr("loading"), p * 100.0)
    };
    let pulse = if ready {
        0.6 + 0.4 * (t * 4.0).sin().abs()
    } else {
        1.0
    };
    ui::text(
        a,
        &msg,
        640.0,
        650.0,
        &ui::TextStyle::body(30.0, crate::rendering::with_alpha(palette::OLD_SNOW, pulse))
            .center()
            .outlined(2.0),
    );
}

fn draw_rotate_prompt(ctx: &Ctx) {
    set_default_camera();
    let sw = screen_width();
    let sh = screen_height();
    draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.1, 0.13, 0.17, 0.96));
    let s = (sw / 720.0).min(sh / 1280.0) * 1.6;
    let c = vec2(sw * 0.5, sh * 0.42);
    let ang = ((ctx.time * 1.2).sin() * 0.5 + 0.5) * std::f32::consts::FRAC_PI_2;
    if let Some((tex, f)) = ctx.assets.frame("ui", "icon_phone") {
        draw_texture_ex(
            tex,
            c.x - 60.0 * s,
            c.y - 100.0 * s,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(120.0 * s, 200.0 * s)),
                source: Some(f.rect),
                rotation: -ang,
                pivot: Some(c),
                ..Default::default()
            },
        );
    }
    let msg = ctx.tr("rotate");
    let size = 34.0 * s * 0.6;
    let font = ctx.assets.body_font.as_ref();
    let d = measure_text(&msg, font, size as u16, 1.0);
    let x = (sw - d.width) * 0.5;
    draw_text_ex(
        &msg,
        x.max(8.0),
        sh * 0.75,
        TextParams {
            font,
            font_size: size as u16,
            color: palette::OLD_SNOW,
            ..Default::default()
        },
    );
}
