//! Main menu: animated title card over the snowy kingdom, settings, controls,
//! records and the entry to the animation preview.

use crate::game::Ctx;
use crate::input::{Action, Device};
use crate::localization::Lang;
use crate::particles::Blizzard;
use crate::rendering::{palette, with_alpha, Sprite};
use crate::scenes::SceneCmd;
use crate::settings::{character_key, Difficulty, GameMode, Quality, CHARACTER_COUNT};
use crate::ui::{self, TextStyle};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    Setup,
    Settings,
    Controls,
    Records,
}

pub struct MenuScene {
    page: Page,
    sel: usize,
    t: f32,
    /// the setup page was opened from "training"
    tutorial: bool,
    bliz: Blizzard,
}

const MAIN: [&str; 6] = [
    "play",
    "tut_restart",
    "settings",
    "controls",
    "records",
    "preview",
];
/// Main menu entries. The animation preview is a developer tool: players never
/// see it; native builds show it only under `SNOW_SIEGE_AUTOPLAY=preview`.
fn main_items() -> Vec<&'static str> {
    let dev = !cfg!(target_arch = "wasm32") && std::env::var("SNOW_SIEGE_AUTOPLAY").as_deref() == Ok("preview");
    MAIN.iter().copied().filter(|i| dev || *i != "preview").collect()
}

const SETTINGS: [&str; 10] = [
    "language",
    "music",
    "sfx",
    "effects",
    "quality",
    "touch_size",
    "touch_opacity",
    "fullscreen",
    "show_fps",
    "back",
];

impl MenuScene {
    pub fn new(ctx: &Ctx) -> MenuScene {
        let mut bliz = Blizzard::new(ctx.quality.flakes);
        bliz.intensity = 0.35;
        MenuScene {
            page: Page::Main,
            sel: 0,
            t: 0.0,
            tutorial: false,
            bliz,
        }
    }

    /// Two people on a small touch screen would cover each other's hands.
    pub fn cramped(ctx: &Ctx) -> bool {
        ctx.input.touch_enabled && crate::platform::css_min_side() < 430.0
    }

    fn setup_items(ctx: &Ctx) -> Vec<&'static str> {
        let mode = ctx.settings.mode();
        let mut v = vec!["mode", "character"];
        if mode != GameMode::Solo {
            v.push("character2");
        }
        v.push("difficulty");
        if mode == GameMode::Duo && Self::cramped(ctx) {
            v.push("use_ai");
        }
        v.push("start");
        v.push("back");
        v
    }

    fn adjustable(item: &str) -> bool {
        matches!(item, "mode" | "character" | "character2" | "difficulty")
    }

    fn items_for(&self, ctx: &Ctx) -> Vec<&'static str> {
        match self.page {
            Page::Main => main_items(),
            Page::Setup => Self::setup_items(ctx),
            Page::Settings => SETTINGS.to_vec(),
            _ => vec!["back"],
        }
    }

    fn rect(&self, i: usize) -> Rect {
        match self.page {
            Page::Main => Rect::new(450.0, 318.0 + i as f32 * 56.0, 380.0, 50.0),
            Page::Setup => Rect::new(330.0, 150.0 + i as f32 * 64.0, 620.0, 54.0),
            Page::Settings => Rect::new(330.0, 150.0 + i as f32 * 50.0, 620.0, 44.0),
            _ => Rect::new(540.0, 626.0, 200.0, 50.0),
        }
    }

    pub fn update(&mut self, ctx: &mut Ctx) -> Option<SceneCmd> {
        let dt = ctx.dt;
        self.t += dt;
        self.bliz.update(dt, 8.0 * dt);
        ctx.input.gameplay_touch = false;
        if ctx.audio.current_music() != Some("music_menu") {
            ctx.audio.play_music(&ctx.assets, "music_menu");
        }
        let items = self.items_for(ctx);
        let n = items.len();
        self.sel = self.sel.min(n - 1);
        if ctx.input.pressed(Action::Down) {
            self.sel = (self.sel + 1) % n;
            ctx.click();
        }
        if ctx.input.pressed(Action::Up) {
            self.sel = (self.sel + n - 1) % n;
            ctx.click();
        }
        let mut activate: Option<(usize, i32)> = None;
        if ctx.input.pressed(Action::Confirm) {
            activate = Some((self.sel, 1));
        }
        let adjustable = |i: usize| {
            self.page == Page::Settings || (self.page == Page::Setup && Self::adjustable(items[i]))
        };
        if adjustable(self.sel) {
            if ctx.input.pressed(Action::Left) {
                activate = Some((self.sel, -1));
            }
            if ctx.input.pressed(Action::Right) {
                activate = Some((self.sel, 1));
            }
        }
        for i in 0..n {
            let r = self.rect(i);
            if r.contains(ctx.input.pointer)
                && ctx.input.device != Device::Touch
                && ctx.input.pointer_pressed
            {
                self.sel = i;
            }
            for tap in ctx.input.taps.clone() {
                if r.contains(tap) {
                    self.sel = i;
                    // left third of a setting row decreases, the rest increases
                    let dir = if adjustable(i) && tap.x < r.x + r.w * 0.33 {
                        -1
                    } else {
                        1
                    };
                    activate = Some((i, dir));
                }
            }
            if r.contains(ctx.input.pointer) && ctx.input.device == Device::Keyboard {
                self.sel = i;
            }
        }
        if ctx.input.pressed(Action::Back) && self.page != Page::Main {
            self.go(Page::Main, ctx);
            return None;
        }
        let (i, dir) = activate?;
        ctx.click();
        let item = items[i];
        match self.page {
            Page::Main => match item {
                "play" => {
                    self.tutorial = false;
                    self.go(Page::Setup, ctx);
                    // land on "Start!" so Enter-Enter starts a game
                    let items = Self::setup_items(ctx);
                    self.sel = items.iter().position(|x| *x == "start").unwrap_or(0);
                }
                "tut_restart" => {
                    self.tutorial = true;
                    self.go(Page::Setup, ctx);
                    let items = Self::setup_items(ctx);
                    self.sel = items.iter().position(|x| *x == "start").unwrap_or(0);
                }
                "settings" => self.go(Page::Settings, ctx),
                "controls" => self.go(Page::Controls, ctx),
                "records" => self.go(Page::Records, ctx),
                "preview" => return Some(SceneCmd::Preview),
                _ => {}
            },
            Page::Setup => {
                let s = &mut ctx.settings;
                let n = CHARACTER_COUNT as i32;
                match item {
                    "mode" => s.mode = (s.mode as i32 + dir).rem_euclid(3) as u8,
                    "character" => {
                        s.character = (s.character as i32 + dir).rem_euclid(n) as u8;
                        // the two heroes should look different
                        if s.mode() != GameMode::Solo && s.partner_character() == s.character {
                            let c = (s.character as i32 + 2).rem_euclid(n) as u8;
                            s.set_partner_character(c);
                        }
                    }
                    "character2" => {
                        let mut c = (s.partner_character() as i32 + dir).rem_euclid(n);
                        if c as u8 == s.character {
                            c = (c + dir).rem_euclid(n);
                        }
                        s.set_partner_character(c as u8);
                    }
                    "difficulty" => s.difficulty = (s.difficulty as i32 + dir).rem_euclid(3) as u8,
                    "use_ai" => s.mode = GameMode::WithAi.to_i(),
                    "start" => {
                        let tut = self.tutorial || !s.tutorial_seen;
                        if tut {
                            s.tutorial_seen = true;
                        }
                        s.save();
                        return Some(SceneCmd::Play { tutorial: tut });
                    }
                    _ => {
                        self.go(Page::Main, ctx);
                        return None;
                    }
                }
                ctx.settings.save();
            }
            Page::Settings => {
                let s = &mut ctx.settings;
                let step =
                    |v: f32, d: i32| ((v + d as f32 * 0.1) * 10.0).round().clamp(0.0, 10.0) / 10.0;
                match item {
                    "language" => {
                        let mut l = s.lang();
                        let k = if dir > 0 { 1 } else { 2 };
                        for _ in 0..k {
                            l = l.next();
                        }
                        s.lang = l.code().to_string();
                    }
                    "music" => s.music = step(s.music, dir),
                    "sfx" => s.sfx = step(s.sfx, dir),
                    "effects" => s.effects = step(s.effects, dir),
                    "quality" => {
                        let q = (s.quality as i32 + dir).rem_euclid(4) as u8;
                        s.quality = q;
                        let touch = ctx.input.touch_enabled;
                        ctx.quality.set_preset(Quality::from_i(q), touch);
                    }
                    "touch_size" => {
                        s.touch_size = ((s.touch_size + dir as f32 * 0.1) * 10.0)
                            .round()
                            .clamp(7.0, 14.0)
                            / 10.0
                    }
                    "touch_opacity" => {
                        s.touch_opacity = ((s.touch_opacity + dir as f32 * 0.1) * 10.0)
                            .round()
                            .clamp(2.0, 10.0)
                            / 10.0
                    }
                    "fullscreen" => crate::platform::toggle_fullscreen(),
                    "show_fps" => s.show_fps = !s.show_fps,
                    _ => {
                        self.go(Page::Main, ctx);
                        return None;
                    }
                }
                ctx.settings.save();
                ctx.apply_settings();
            }
            _ => self.go(Page::Main, ctx),
        }
        None
    }

    fn go(&mut self, p: Page, ctx: &mut Ctx) {
        self.page = p;
        self.sel = 0;
        ctx.input.consume_all();
    }

    pub fn draw(&mut self, ctx: &mut Ctx) {
        let t = self.t;
        ctx.renderer.warmth = 0.0;
        ctx.renderer.frost = 0.0;
        ctx.renderer.desaturate = 0.1;
        ctx.renderer.begin_ui();
        crate::scenes::gameplay::draw_backdrop(ctx, t * 30.0, ctx.time, 0.25, 0.0, &[]);
        let a = &ctx.assets;
        if let Some(tex) = a.tex("environment/ground.png") {
            crate::rendering::tile_h(tex, 0.0, 1280.0, 640.0, 1.0, -t * 30.0, WHITE);
        }
        self.bliz.draw(a, 0, 0.8);
        // hero and king duel on the cover
        let hero_bob = (t * 2.2).sin() * 4.0;
        let cover = match ctx.settings.character {
            1 => a.frame("guests", "santa"),
            2 => a.frame("guests", "marie"),
            3 => a.frame("guests", "cadet"),
            _ => a.frame("hero", "front"),
        };
        if let Some((tex, f)) = cover {
            crate::rendering::draw_frame(
                tex,
                &f,
                vec2(220.0, 650.0 + hero_bob * 0.2),
                &Sprite {
                    scale: 0.95,
                    sy: 1.0 + (t * 2.2).sin() * 0.015,
                    sway: (t * 1.7).sin() * 6.0,
                    ..Default::default()
                },
            );
        }
        let mode = ctx.settings.mode();
        let partner = if self.page == Page::Setup && mode != GameMode::Solo {
            match ctx.settings.partner_character() {
                1 => a.frame("guests", "santa"),
                2 => a.frame("guests", "marie"),
                3 => a.frame("guests", "cadet"),
                _ => a.frame("hero", "front"),
            }
        } else {
            None
        };
        if let Some((tex, f)) = partner {
            crate::rendering::draw_frame(
                tex,
                &f,
                vec2(1070.0, 650.0 - hero_bob * 0.2),
                &Sprite {
                    scale: 0.95,
                    flip: true,
                    sy: 1.0 + (t * 2.4 + 1.0).sin() * 0.015,
                    sway: (t * 1.5 + 1.0).sin() * 6.0,
                    ..Default::default()
                },
            );
        } else if let Some((tex, f)) = a.frame("king", "a_taunt") {
            crate::rendering::draw_frame(
                tex,
                &f,
                vec2(1080.0, 660.0),
                &Sprite {
                    scale: 0.62,
                    flip: true,
                    sy: 1.0 + (t * 1.6).sin() * 0.02,
                    wave: (4.0, t * 6.0),
                    ..Default::default()
                },
            );
        }
        self.bliz.draw(a, 1, 1.0);
        let lang = ctx.lang();
        match self.page {
            Page::Main => {
                let sway = (t * 1.3).sin() * 0.02;
                let st = TextStyle {
                    size: 118.0 * (1.0 + sway * 0.5),
                    ..TextStyle::title(118.0)
                };
                ui::text(a, &ctx.tr("title"), 640.0, 150.0, &st);
                let mut sub = TextStyle::title(60.0);
                sub.color = palette::OLD_SNOW;
                ui::text(a, &ctx.tr("title2"), 640.0, 225.0, &sub);
                ui::text(
                    a,
                    &ctx.tr("subtitle"),
                    640.0,
                    280.0,
                    &TextStyle::body(22.0, palette::OLD_SNOW)
                        .center()
                        .outlined(1.5),
                );
                for (i, item) in main_items().iter().enumerate() {
                    let label = if *item == "tut_restart" {
                        ctx.tr("controls_tutorial")
                    } else {
                        ctx.tr(item)
                    };
                    ui::button(a, &ctx.input, self.rect(i), &label, i == self.sel, t);
                }
                ui::text(
                    a,
                    &ctx.tr("credits"),
                    640.0,
                    712.0,
                    &TextStyle::body(14.0, with_alpha(palette::OLD_SNOW, 0.7)).center(),
                );
            }
            Page::Setup => {
                ui::panel(a, Rect::new(300.0, 30.0, 680.0, 670.0), 0.97);
                ui::text(
                    a,
                    &ctx.tr(if self.tutorial { "controls_tutorial" } else { "new_game" }),
                    640.0,
                    104.0,
                    &TextStyle::title(50.0),
                );
                let items = Self::setup_items(ctx);
                let s = &ctx.settings;
                let mut last_y = 0.0;
                for (i, item) in items.iter().enumerate() {
                    let r = self.rect(i);
                    last_y = r.y + r.h;
                    let focus = i == self.sel;
                    if matches!(*item, "start" | "back" | "use_ai") {
                        let label = ctx.tr(item);
                        let rr = Rect::new(r.x + 110.0, r.y, r.w - 220.0, r.h);
                        ui::button(a, &ctx.input, rr, &label, focus, t);
                        continue;
                    }
                    if focus {
                        draw_rectangle(
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            with_alpha(palette::OLD_GOLD, 0.25 + 0.1 * (t * 5.0).sin()),
                        );
                    }
                    let col = if focus { palette::RED_COAT } else { palette::INK };
                    let (name, val) = match *item {
                        "mode" => (ctx.tr("mode"), ctx.tr(mode.key())),
                        "character" => (
                            ctx.tr(if mode == GameMode::Solo { "character" } else { "hero_p1" }),
                            ctx.tr(character_key(s.character)),
                        ),
                        "character2" => (
                            ctx.tr(if mode == GameMode::WithAi { "ally" } else { "hero_p2" }),
                            ctx.tr(character_key(s.partner_character())),
                        ),
                        _ => (
                            ctx.tr("difficulty"),
                            ctx.tr(Difficulty::from_i(s.difficulty).key()),
                        ),
                    };
                    ui::text(a, &name, r.x + 20.0, r.y + 36.0, &TextStyle::body(24.0, col));
                    ui::text(
                        a,
                        &format!("‹  {val}  ›"),
                        r.x + r.w - 20.0,
                        r.y + 36.0,
                        &TextStyle::body(24.0, col).right(),
                    );
                    if *item == "difficulty" {
                        let icon = match s.difficulty() {
                            Difficulty::Cozy => "ui/difficulty_cozy.png",
                            Difficulty::Classic => "ui/difficulty_classic.png",
                            Difficulty::Challenge => "ui/difficulty_challenge.png",
                        };
                        if let Some(tex) = a.tex(icon) {
                            // right beside the value it illustrates
                            let vw = ui::measure(a, &format!("‹  {val}  ›"), 24.0, ui::FontKind::Body).x;
                            let ix = r.x + r.w - 20.0 - vw - 46.0;
                            draw_texture_ex(tex, ix, r.y + 7.0, WHITE,
                                DrawTextureParams { dest_size: Some(vec2(40.0, 40.0)), ..Default::default() });
                        }
                    }
                }
                // what the mode means, and a nudge on small phones
                let desc = match mode {
                    GameMode::Solo => "mode_solo_desc",
                    GameMode::WithAi => "mode_ai_desc",
                    GameMode::Duo => "mode_duo_desc",
                };
                let y = last_y + 34.0;
                if mode == GameMode::Duo && Self::cramped(ctx) {
                    // on a small phone the hint replaces the description
                    ui::paragraph(a, &ctx.tr("small_screen_hint"), 350.0, y, 580.0,
                        &TextStyle::body(21.0, palette::RED_COAT));
                } else {
                    ui::paragraph(a, &ctx.tr(desc), 350.0, y, 580.0, &TextStyle::body(20.0, palette::INK));
                }
            }
            Page::Settings => {
                ui::panel(a, Rect::new(300.0, 40.0, 680.0, 660.0), 0.97);
                ui::text(
                    a,
                    &ctx.tr("settings"),
                    640.0,
                    118.0,
                    &TextStyle::title(54.0),
                );
                let s = &ctx.settings;
                for (i, item) in SETTINGS.iter().enumerate() {
                    let r = self.rect(i);
                    let focus = i == self.sel;
                    if focus {
                        draw_rectangle(
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            with_alpha(palette::OLD_GOLD, 0.25 + 0.1 * (t * 5.0).sin()),
                        );
                    }
                    let col = if focus {
                        palette::RED_COAT
                    } else {
                        palette::INK
                    };
                    let name = if *item == "language" {
                        ctx.tr("language")
                    } else {
                        ctx.tr(item)
                    };
                    ui::text(
                        a,
                        &name,
                        r.x + 20.0,
                        r.y + 31.0,
                        &TextStyle::body(24.0, col),
                    );
                    let pct = |v: f32| format!("{:.0}%", v * 100.0);
                    let val = match *item {
                        "language" => ctx.tr("lang_name"),
                        "music" => pct(s.music),
                        "sfx" => pct(s.sfx),
                        "effects" => pct(s.effects),
                        "quality" => ctx.tr(Quality::from_i(s.quality).key()),
                        "touch_size" => pct(s.touch_size),
                        "touch_opacity" => pct(s.touch_opacity),
                        "fullscreen" => ctx.tr(if crate::platform::is_fullscreen() {
                            "on"
                        } else {
                            "off"
                        }),
                        "show_fps" => ctx.tr(if s.show_fps { "on" } else { "off" }),
                        _ => String::new(),
                    };
                    if !val.is_empty() {
                        ui::text(
                            a,
                            &format!("‹  {val}  ›"),
                            r.x + r.w - 20.0,
                            r.y + 31.0,
                            &TextStyle::body(24.0, col).right(),
                        );
                    }
                }
                let _ = lang;
            }
            Page::Controls => {
                ui::panel(a, Rect::new(200.0, 40.0, 880.0, 640.0), 0.97);
                ui::text(
                    a,
                    &ctx.tr("controls"),
                    640.0,
                    118.0,
                    &TextStyle::title(54.0),
                );
                let rows: [(&str, Action, &str); 11] = [
                    ("act_move", Action::Right, "btn_joystick"),
                    ("act_jump", Action::Jump, "btn_jump"),
                    ("act_shoot", Action::Shoot, "btn_shoot"),
                    ("act_slash", Action::Slash, "btn_slash"),
                    ("act_slide", Action::Slide, "btn_slide"),
                    ("act_collect", Action::Collect, "btn_collect"),
                    ("act_build", Action::Build, "btn_build"),
                    ("act_select", Action::SelectNext, "btn_select"),
                    ("act_roll", Action::Roll, "btn_roll"),
                    ("act_ult", Action::Ult, "btn_ult"),
                    ("act_pause", Action::Pause, "btn_skip"),
                ];
                for (i, (name, act, touch)) in rows.iter().enumerate() {
                    let y = 180.0 + i as f32 * 37.0;
                    ui::text(
                        a,
                        &ctx.tr(name),
                        250.0,
                        y,
                        &TextStyle::body(22.0, palette::INK),
                    );
                    if ctx.input.show_touch() {
                        ui::text(a, &ctx.tr(touch), 1030.0, y, &TextStyle::body(22.0, palette::RED_COAT).right());
                    } else {
                        let (k, loc) = ctx.input.label(*act);
                        let solo = if loc { ctx.tr(k) } else { k.to_string() };
                        ui::text(a, &solo, 640.0, y, &TextStyle::body(19.0, palette::RED_COAT).center());
                        for pl in 0..2 {
                            ui::text(
                                a,
                                crate::input::key_label(pl, *act),
                                800.0 + pl as f32 * 170.0,
                                y,
                                &TextStyle::body(19.0, crate::scenes::gameplay::player_color(pl)).center().outlined(1.0),
                            );
                        }
                    }
                }
                if ctx.input.show_touch() {
                    ui::paragraph(a, &ctx.tr("controls_touch_duo"), 250.0, 572.0, 780.0,
                        &TextStyle::body(18.0, palette::INK));
                } else {
                    for (k, x) in [("col_solo", 640.0), ("col_p1", 800.0), ("col_p2", 970.0)] {
                        ui::text(a, &ctx.tr(k), x, 150.0, &TextStyle::body(18.0, palette::INK).center());
                    }
                    ui::text(a, &format!("{}: {}", ctx.tr("act_revive"), ctx.tr("revive_how")), 250.0, 580.0,
                        &TextStyle::body(18.0, palette::INK));
                    ui::text(a, &ctx.tr("controls_pads"), 250.0, 604.0, &TextStyle::body(16.0, palette::INK));
                }
                ui::button(a, &ctx.input, self.rect(0), &ctx.tr("back"), true, t);
            }
            Page::Records => {
                ui::panel(a, Rect::new(340.0, 90.0, 600.0, 480.0), 0.97);
                ui::text(a, &ctx.tr("records"), 640.0, 168.0, &TextStyle::title(54.0));
                let r = &ctx.records;
                if r.runs == 0 {
                    ui::text(
                        a,
                        &ctx.tr("no_records"),
                        640.0,
                        330.0,
                        &TextStyle::body(26.0, palette::INK).center(),
                    );
                } else {
                    let tm = if r.best_time > 0.0 {
                        format!(
                            "{}:{:02}",
                            (r.best_time / 60.0) as u32,
                            (r.best_time % 60.0) as u32
                        )
                    } else {
                        "—".into()
                    };
                    let rows = [
                        ("best_time", tm),
                        ("best_score", r.best_score.to_string()),
                        ("wins", r.wins.to_string()),
                        ("runs", r.runs.to_string()),
                    ];
                    for (i, (k, v)) in rows.iter().enumerate() {
                        let y = 250.0 + i as f32 * 60.0;
                        ui::text(
                            a,
                            &ctx.tr(k),
                            400.0,
                            y,
                            &TextStyle::body(28.0, palette::INK),
                        );
                        ui::text(
                            a,
                            v,
                            880.0,
                            y,
                            &TextStyle::body(28.0, palette::RED_COAT).right(),
                        );
                    }
                }
                ui::button(a, &ctx.input, self.rect(0), &ctx.tr("back"), true, t);
            }
        }
        if matches!(lang, Lang::Ru | Lang::Kk | Lang::En) && self.page == Page::Main {
            let hint = if ctx.input.show_touch() {
                String::new()
            } else {
                "↑↓ Enter".to_string()
            };
            ui::text(
                a,
                &hint,
                1260.0,
                712.0,
                &TextStyle::body(14.0, with_alpha(palette::OLD_SNOW, 0.6)).right(),
            );
        }
    }
}
