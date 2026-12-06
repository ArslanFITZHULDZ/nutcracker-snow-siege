//! Interface in the style of 1930s title cards: inked lettering, parchment
//! panels, wooden plaques, hearts and snowflakes. Text, buttons, iris wipes,
//! HUD and the touch controls overlay.

use crate::assets::Assets;
use crate::input::{Input, TouchButton};
use crate::localization::{Lang, Strings};
use crate::rendering::{nine_slice, palette, with_alpha, Sprite};
use crate::world::{BuildKind, World};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FontKind {
    Title,
    Body,
}

pub struct TextStyle {
    pub size: f32,
    pub color: Color,
    pub outline: f32,
    pub outline_color: Color,
    pub shadow: bool,
    pub align: Align,
    pub font: FontKind,
}

impl TextStyle {
    pub fn body(size: f32, color: Color) -> TextStyle {
        TextStyle {
            size,
            color,
            outline: 0.0,
            outline_color: palette::INK,
            shadow: false,
            align: Align::Left,
            font: FontKind::Body,
        }
    }
    pub fn title(size: f32) -> TextStyle {
        TextStyle {
            size,
            color: palette::OLD_GOLD,
            outline: size * 0.07,
            outline_color: palette::INK,
            shadow: true,
            align: Align::Center,
            font: FontKind::Title,
        }
    }
    pub fn center(mut self) -> Self {
        self.align = Align::Center;
        self
    }
    pub fn right(mut self) -> Self {
        self.align = Align::Right;
        self
    }
    pub fn outlined(mut self, w: f32) -> Self {
        self.outline = w;
        self
    }
}

/// Scale for glyph rasterisation so text stays crisp at any canvas resolution.
pub static mut TEXT_RASTER_SCALE: f32 = 1.0;

fn raster_scale() -> f32 {
    unsafe { TEXT_RASTER_SCALE }
}

pub fn set_raster_scale(s: f32) {
    unsafe { TEXT_RASTER_SCALE = s.clamp(0.5, 2.0) }
}

fn font<'a>(assets: &'a Assets, k: FontKind) -> Option<&'a Font> {
    match k {
        FontKind::Title => assets.title_font.as_ref().or(assets.body_font.as_ref()),
        FontKind::Body => assets.body_font.as_ref(),
    }
}

const BUCKETS: [u16; 9] = [14, 18, 22, 28, 36, 48, 64, 96, 128];

/// Glyphs are rasterised at a few fixed sizes only (animated text scales the quads).
fn raster(size: f32) -> (u16, f32) {
    let rs = raster_scale();
    let want = size * rs;
    let fs = *BUCKETS.iter().find(|b| **b as f32 >= want).unwrap_or(&128);
    (fs, size / fs as f32)
}

pub fn measure(assets: &Assets, s: &str, size: f32, k: FontKind) -> Vec2 {
    let (fs, sc) = raster(size);
    let d = measure_text(s, font(assets, k), fs, sc);
    vec2(d.width, d.height)
}

/// Draw text; `y` is the baseline. Returns the width.
pub fn text(assets: &Assets, s: &str, x: f32, y: f32, st: &TextStyle) -> f32 {
    let (fs, sc) = raster(st.size);
    let f = font(assets, st.font);
    let dim = measure_text(s, f, fs, sc);
    let x = match st.align {
        Align::Left => x,
        Align::Center => x - dim.width * 0.5,
        Align::Right => x - dim.width,
    };
    let params = |c: Color| TextParams {
        font: f,
        font_size: fs,
        font_scale: sc,
        font_scale_aspect: 1.0,
        rotation: 0.0,
        color: c,
    };
    if st.shadow {
        draw_text_ex(
            s,
            x + st.size * 0.06,
            y + st.size * 0.08,
            params(with_alpha(palette::INK, 0.6 * st.color.a)),
        );
    }
    if st.outline > 0.0 {
        let o = st.outline;
        let oc = with_alpha(st.outline_color, st.color.a);
        for (dx, dy) in [
            (-o, 0.0),
            (o, 0.0),
            (0.0, -o),
            (0.0, o),
            (-o * 0.7, -o * 0.7),
            (o * 0.7, -o * 0.7),
            (-o * 0.7, o * 0.7),
            (o * 0.7, o * 0.7),
        ] {
            draw_text_ex(s, x + dx, y + dy, params(oc));
        }
    }
    draw_text_ex(s, x, y, params(st.color));
    dim.width
}

/// Word-wrapped paragraph; returns height used.
pub fn paragraph(assets: &Assets, s: &str, x: f32, y: f32, width: f32, st: &TextStyle) -> f32 {
    let mut line = String::new();
    let mut yy = y;
    let lh = st.size * 1.3;
    for word in s.split_whitespace() {
        let trial = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if measure(assets, &trial, st.size, st.font).x > width && !line.is_empty() {
            text(assets, &line, x, yy, st);
            yy += lh;
            line = word.to_string();
        } else {
            line = trial;
        }
    }
    if !line.is_empty() {
        text(assets, &line, x, yy, st);
        yy += lh;
    }
    yy - y
}

pub fn panel(assets: &Assets, r: Rect, alpha: f32) {
    nine_slice(assets, "panel", r, 34.0, Color::new(1.0, 1.0, 1.0, alpha));
}

pub fn plaque(assets: &Assets, r: Rect, alpha: f32) {
    nine_slice(assets, "wood", r, 22.0, Color::new(1.0, 1.0, 1.0, alpha));
}

/// Menu button. Returns true when activated by pointer.
pub fn button(assets: &Assets, input: &Input, r: Rect, label: &str, focused: bool, t: f32) -> bool {
    let hover = r.contains(input.pointer) && input.device != crate::input::Device::Touch;
    let hot = hover || focused;
    let wob = if hot { (t * 6.0).sin() * 2.0 } else { 0.0 };
    let rr = Rect::new(r.x - wob * 0.5, r.y - wob * 0.3, r.w + wob, r.h + wob * 0.6);
    plaque(assets, rr, 1.0);
    if hot {
        // little ink snowflakes either side
        if let Some((tex, f)) = assets.frame("fx", "snowflake") {
            for (sx, rot) in [(rr.x - 26.0, t * 2.0), (rr.x + rr.w + 26.0, -t * 2.0)] {
                crate::rendering::draw_frame(
                    tex,
                    &f,
                    vec2(sx, rr.y + rr.h * 0.5),
                    &Sprite {
                        scale: 0.5,
                        rot,
                        ..Default::default()
                    },
                );
            }
        }
    }
    let col = if hot {
        palette::OLD_SNOW
    } else {
        Color::new(0.93, 0.86, 0.72, 1.0)
    };
    let st = TextStyle {
        size: 30.0,
        color: col,
        outline: 2.0,
        outline_color: palette::INK,
        shadow: false,
        align: Align::Center,
        font: FontKind::Body,
    };
    text(
        assets,
        label,
        rr.x + rr.w * 0.5,
        rr.y + rr.h * 0.5 + 11.0,
        &st,
    );
    input.taps.iter().any(|p| r.contains(*p))
}

/// Iris wipe: `open` 0 = closed (black), 1 = fully open.
pub fn iris(center: Vec2, open: f32) {
    if open >= 0.999 {
        return;
    }
    let max_r = 1500.0;
    let r = (open.clamp(0.0, 1.0)).powf(1.6) * max_r;
    // ink everywhere outside the circle: a triangle-strip annulus out to well
    // past the screen corners (draw_poly_lines with a huge thickness leaves
    // the outside unfilled on many GPUs, so it is built by hand)
    let outer = 3000.0;
    let n = 96;
    for i in 0..n {
        let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
        let (d0, d1) = (vec2(a0.cos(), a0.sin()), vec2(a1.cos(), a1.sin()));
        let (i0, i1) = (center + d0 * r, center + d1 * r);
        let (o0, o1) = (center + d0 * outer, center + d1 * outer);
        draw_triangle(i0, o0, o1, palette::INK);
        draw_triangle(i0, o1, i1, palette::INK);
    }
    if r < 2.0 {
        draw_rectangle(0.0, 0.0, 1280.0, 720.0, palette::INK);
    } else {
        // inked rim
        draw_poly_lines(
            center.x,
            center.y,
            96,
            r + 3.0,
            0.0,
            8.0,
            Color::new(0.08, 0.08, 0.08, 1.0),
        );
    }
}

fn bar(x: f32, y: f32, w: f32, h: f32, frac: f32, fill: Color, back: Color) {
    draw_rectangle(x - 3.0, y - 3.0, w + 6.0, h + 6.0, palette::INK);
    draw_rectangle(x, y, w, h, back);
    draw_rectangle(x, y, w * frac.clamp(0.0, 1.0), h, fill);
    draw_rectangle(
        x,
        y,
        w * frac.clamp(0.0, 1.0),
        h * 0.35,
        with_alpha(WHITE, 0.25),
    );
}

fn spr(assets: &Assets, atlas: &str, frame: &str, pos: Vec2, sp: &Sprite) {
    if let Some((tex, f)) = assets.frame(atlas, frame) {
        crate::rendering::draw_frame(tex, &f, pos, sp);
    }
}

/// Portrait, hearts, snow and chosen fort for one hero.
#[allow(clippy::too_many_arguments)]
fn hero_plaque(
    assets: &Assets,
    w: &World,
    _input: &Input,
    strings: &Strings,
    lang: Lang,
    pi: usize,
    r: Rect,
    compact: bool,
    t: f32,
) {
    let p = &w.players[pi];
    let maxhp = w.bal.player.max_hp;
    let k = r.h / 112.0;
    plaque(assets, r, 0.95);
    let face = vec2(r.x + 56.0 * k, r.y + 54.0 * k);
    if p.character == 0 {
        let head = if !p.alive() {
            "head_stun"
        } else if p.flash > 0.0 {
            "head_hurt"
        } else if w.in_ult(pi) {
            "head_angry"
        } else if p.hp <= 2 {
            "head_surprise"
        } else if w.outcome.is_some() {
            "head_laugh"
        } else {
            "head_idle"
        };
        spr(
            assets,
            "hero",
            head,
            face,
            &Sprite {
                scale: 0.62 * k,
                rot: (t * 2.0).sin() * 0.04,
                ..Default::default()
            },
        );
    } else {
        let name = ["hero", "santa", "marie", "cadet"][(p.character as usize).min(3)];
        spr(
            assets,
            "guests",
            name,
            vec2(face.x, r.y + r.h - 8.0 * k),
            &Sprite {
                scale: 0.43 * k,
                rot: if p.alive() { (t * 2.0).sin() * 0.04 } else { -0.5 },
                color: if p.alive() { WHITE } else { Color::new(0.6, 0.6, 0.7, 1.0) },
                mix: if p.flash > 0.0 { Some(Color::new(1.0, 1.0, 1.0, p.flash * 0.8)) } else { None },
                ..Default::default()
            },
        );
    }
    if compact {
        // player tag in the corner
        let col = crate::scenes::gameplay::player_color(pi);
        let tag = if p.ai {
            strings.get(lang, "ai_tag").to_string()
        } else {
            format!("P{}", pi + 1)
        };
        text(
            assets,
            &tag,
            r.x + 14.0,
            r.y + r.h - 10.0,
            &TextStyle::body(18.0, col).outlined(1.4),
        );
    }
    let hx = r.x + 122.0 * k;
    let step = (if compact { 31.0 } else { 38.0f32 }).min((r.x + r.w - 24.0 - hx) / maxhp.max(1) as f32);
    for i in 0..maxhp {
        let x = hx + i as f32 * step;
        let full = i < p.hp;
        let beat = if full && i == p.hp - 1 && p.hp <= 2 {
            1.0 + (t * 8.0).sin().abs() * 0.15
        } else {
            1.0
        };
        let name = if full { "heart_full" } else { "heart_broken" };
        spr(
            assets,
            "ui",
            name,
            vec2(x, r.y + 34.0 * k),
            &Sprite {
                scale: 0.46 * beat * if compact { 0.82 } else { 1.0 },
                color: if full { WHITE } else { with_alpha(WHITE, 0.55) },
                ..Default::default()
            },
        );
    }
    if !p.alive() && w.outcome.is_none() {
        let left = (crate::player::RESPAWN_TIME - p.state_t).max(0.0).ceil();
        text(
            assets,
            &strings.fmt(lang, "revive_in", &[("N", &format!("{left:.0}"))]),
            hx - 8.0,
            r.y + r.h - 18.0 * k,
            &TextStyle::body(18.0, palette::OLD_GOLD).outlined(1.5),
        );
        return;
    }
    // snow meter
    let sy = r.y + 80.0 * k;
    spr(
        assets,
        "fx",
        "snowflake",
        vec2(hx + 6.0, sy + 10.0),
        &Sprite {
            scale: 0.42 * k,
            rot: t * 0.5,
            ..Default::default()
        },
    );
    let bw = if compact { 110.0 } else { 150.0 };
    let frac = p.snow / w.bal.player.max_snow;
    bar(
        hx + 30.0,
        sy,
        bw,
        18.0 * k,
        frac,
        Color::new(0.85, 0.93, 1.0, 1.0),
        palette::WINTER_NIGHT,
    );
    text(
        assets,
        &format!("{}", p.snow.floor() as i32),
        hx + 38.0 + bw,
        sy + 16.0 * k,
        &TextStyle::body(20.0 * k.max(0.9), palette::OLD_SNOW).outlined(1.5),
    );
    if compact {
        // selected fort and its cost
        let f = match p.selected {
            BuildKind::Wall => "wall_full",
            BuildKind::Tower => "tower_full",
            BuildKind::Snowman => "snowman",
        };
        let afford = p.snow >= w.build_cost(p.selected);
        spr(
            assets,
            "snow",
            f,
            vec2(r.x + r.w - 28.0, r.y + r.h - 10.0),
            &Sprite {
                scale: 0.2,
                color: if afford { WHITE } else { Color::new(0.55, 0.55, 0.6, 0.8) },
                ..Default::default()
            },
        );
    }
}

/// In-game HUD.
pub fn hud(assets: &Assets, w: &World, input: &Input, strings: &Strings, lang: Lang, t: f32) {
    let coop = w.players.len() > 1;
    if coop {
        // two compact plaques stacked on the left
        for pi in 0..w.players.len() {
            hero_plaque(assets, w, input, strings, lang, pi, Rect::new(10.0, 8.0 + pi as f32 * 100.0, 330.0, 94.0), true, t);
        }
    } else {
        hero_plaque(assets, w, input, strings, lang, 0, Rect::new(14.0, 12.0, 360.0, 112.0), false, t);
    }
    let p = &w.players[0];

    // --- wave & castle (the tutorial prompt takes this spot during training)
    let tutorial = matches!(w.waves.stage, crate::waves::Stage::Tutorial);
    if !tutorial {
    let cx = 640.0;
    plaque(assets, Rect::new(cx - 170.0, 10.0, 340.0, 70.0), 0.95);
    let wave_label = match w.waves.stage {
        crate::waves::Stage::Tutorial => strings.get(lang, "controls").to_string(),
        crate::waves::Stage::BossIntro | crate::waves::Stage::Boss | crate::waves::Stage::Done => {
            strings
                .get(lang, "boss_banner")
                .trim_end_matches('!')
                .to_string()
        }
        _ => strings.fmt(lang, "wave_of", &[("N", &w.waves.wave_number().max(1).to_string())]),
    };
    text(
        assets,
        &wave_label,
        cx,
        38.0,
        &TextStyle::body(22.0, palette::OLD_SNOW)
            .center()
            .outlined(1.5),
    );
    if let Some(tex) = assets.tex("environment/castle.png") {
        let sh = if w.castle_flash > 0.0 {
            (t * 60.0).sin() * 3.0
        } else {
            0.0
        };
        draw_texture_ex(
            tex,
            cx - 155.0 + sh,
            44.0,
            if w.castle_flash > 0.0 {
                Color::new(1.0, 0.6, 0.6, 1.0)
            } else {
                WHITE
            },
            DrawTextureParams {
                dest_size: Some(vec2(48.0, 28.0)),
                ..Default::default()
            },
        );
    }
    let cf = w.castle_hp / w.bal.castle.max_hp;
    let ccol = if cf > 0.5 {
        palette::OLD_GOLD
    } else if cf > 0.25 {
        Color::new(0.9, 0.55, 0.2, 1.0)
    } else {
        palette::RED_COAT
    };
    bar(
        cx - 98.0,
        50.0,
        250.0,
        16.0,
        cf,
        ccol,
        Color::new(0.2, 0.1, 0.1, 1.0),
    );
    }

    // --- ultimate gauge
    let gx = 1280.0 - 340.0;
    let gy = 16.0;
    if let (Some((tb, fb)), Some((tf, ff))) = (
        assets.frame("ui", "gauge_bg"),
        assets.frame("ui", "gauge_frame"),
    ) {
        crate::rendering::draw_frame(tb, &fb, vec2(gx, gy), &Sprite::default());
        let charge = (w.ult.charge / 100.0).clamp(0.0, 1.0);
        let fill_w = (fb.rect.w - 14.0) * charge;
        let ready = w.ult.ready();
        let pulse = if ready {
            0.75 + 0.25 * (t * 7.0).sin()
        } else {
            1.0
        };
        draw_rectangle(
            gx + 7.0,
            gy + 7.0,
            fill_w,
            fb.rect.h - 14.0,
            Color::new(0.62 * pulse, 0.82 * pulse, 1.0 * pulse, 1.0),
        );
        draw_rectangle(
            gx + 7.0,
            gy + 7.0,
            fill_w,
            (fb.rect.h - 14.0) * 0.35,
            with_alpha(WHITE, 0.35),
        );
        crate::rendering::draw_frame(tf, &ff, vec2(gx, gy), &Sprite::default());
        spr(
            assets,
            "fx",
            "u_ice_star",
            vec2(gx - 6.0, gy + 22.0),
            &Sprite {
                scale: 0.42
                    * if ready {
                        1.0 + 0.1 * (t * 9.0).sin()
                    } else {
                        1.0
                    },
                rot: t * if ready { 2.0 } else { 0.3 },
                ..Default::default()
            },
        );
        let label = strings.get(lang, "ultimate");
        text(
            assets,
            label,
            gx + 160.0,
            gy + 30.0,
            &TextStyle::body(18.0, palette::OLD_SNOW)
                .center()
                .outlined(1.5),
        );
        if ready && !input.show_touch() && !input.dual {
            let (k, _) = input.label(crate::input::Action::Ult);
            text(
                assets,
                k,
                gx + 160.0,
                gy + 66.0,
                &TextStyle::body(22.0, palette::OLD_GOLD)
                    .center()
                    .outlined(2.0),
            );
        }
    }

    // --- fort selection (top-right under gauge)
    let kinds = [BuildKind::Wall, BuildKind::Tower, BuildKind::Snowman];
    let frames = ["wall_full", "tower_full", "snowman"];
    for (i, k) in kinds.iter().enumerate() {
        if coop {
            break;
        }
        let x = 1280.0 - 250.0 + i as f32 * 78.0;
        let y = 86.0;
        let sel = p.selected == *k;
        let r = Rect::new(x - 34.0, y, 68.0, 68.0);
        nine_slice(
            assets,
            if sel { "panel" } else { "wood" },
            r,
            16.0,
            Color::new(1.0, 1.0, 1.0, if sel { 1.0 } else { 0.8 }),
        );
        let cost = w.build_cost(*k);
        let afford = p.snow >= cost;
        spr(
            assets,
            "snow",
            frames[i],
            vec2(x, y + 56.0),
            &Sprite {
                scale: 0.26,
                color: if afford {
                    WHITE
                } else {
                    Color::new(0.55, 0.55, 0.6, 0.8)
                },
                ..Default::default()
            },
        );
        text(
            assets,
            &format!("{}", cost as i32),
            x + 26.0,
            y + 64.0,
            &TextStyle::body(
                15.0,
                if afford {
                    palette::OLD_SNOW
                } else {
                    palette::RED_COAT
                },
            )
            .right()
            .outlined(1.5),
        );
        if !input.show_touch() {
            text(
                assets,
                &format!("{}", i + 1),
                x - 26.0,
                y + 18.0,
                &TextStyle::body(15.0, palette::OLD_GOLD).outlined(1.5),
            );
        }
    }

    // --- boss bar
    if let Some(b) = &w.boss {
        if b.state != crate::bosses::mouse_king::KState::Dead {
            let top = input.dual && input.show_touch();
            let bw = if top { 420.0 } else { 620.0 };
            let bx = 640.0 - bw * 0.5;
            let by = if top { 120.0 } else { 670.0 };
            plaque(
                assets,
                Rect::new(bx - 70.0, by - 30.0, bw + 100.0, 60.0),
                0.95,
            );
            let frac = b.hp / b.max_hp;
            let shake = if b.flash > 0.5 {
                rand::gen_range(-2.0, 2.0)
            } else {
                0.0
            };
            bar(
                bx + shake,
                by - 8.0,
                bw,
                20.0,
                frac,
                palette::RED_COAT,
                Color::new(0.15, 0.08, 0.08, 1.0),
            );
            for m in [w.bal.boss.phase2_at, w.bal.boss.phase3_at] {
                draw_rectangle(bx + bw * m - 2.0, by - 12.0, 4.0, 28.0, palette::OLD_GOLD);
            }
            spr(
                assets,
                "king",
                "ahead_a",
                vec2(bx - 38.0, by + 22.0),
                &Sprite {
                    scale: 0.32,
                    ..Default::default()
                },
            );
        }
    }

    // --- tutorial prompt
    if let Some((key, args)) = w.tutorial_prompt() {
        let mut filled: Vec<(String, String)> = Vec::new();
        for (ph, act) in args.iter() {
            let (lbl, localized) = input.label(*act);
            let s = if localized {
                strings.get(lang, lbl).to_string()
            } else {
                lbl.to_string()
            };
            filled.push((ph.to_string(), s));
        }
        let refs: Vec<(&str, &str)> = filled
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let msg = strings.fmt(lang, key, &refs);
        // top centre, between the hero plaques and the ultimate gauge
        let r = Rect::new(640.0 - 275.0, 12.0, 550.0, 96.0);
        let bob = (t * 2.0).sin() * 3.0;
        panel(assets, Rect::new(r.x, r.y + bob, r.w, r.h), 0.97);
        paragraph(
            assets,
            &msg,
            r.x + 34.0,
            r.y + 40.0 + bob,
            r.w - 68.0,
            &TextStyle::body(20.0, palette::INK),
        );
        let step = w.waves.tutorial_step as usize;
        let total = crate::scenes::tutorial::STEPS.len();
        for i in 0..total {
            let c = if i < step {
                palette::RED_COAT
            } else if i == step {
                palette::OLD_GOLD
            } else {
                with_alpha(palette::INK, 0.3)
            };
            draw_circle(
                r.x + r.w * 0.5 - (total as f32 - 1.0) * 11.0 + i as f32 * 22.0,
                r.y + r.h - 12.0 + bob,
                5.0,
                c,
            );
        }
        let (lbl, localized) = input.label(crate::input::Action::Skip);
        let s = if localized {
            strings.get(lang, lbl).to_string()
        } else {
            lbl.to_string()
        };
        let skip = strings.fmt(lang, "tut_skip", &[("SKIP", &s)]);
        text(
            assets,
            &skip,
            r.x + r.w * 0.5,
            r.y + r.h + 28.0,
            &TextStyle::body(16.0, palette::OLD_SNOW)
                .center()
                .outlined(1.5),
        );
    }

    // --- banners
    for b in &w.banners {
        let k = b.t / b.dur;
        let a = ((1.0 - k) * 4.0).min(1.0) * (b.t * 6.0).min(1.0);
        let mut s = strings.get(lang, &b.key).replace("{N}", &b.arg);
        // hints name a control: show the player's actual key / button
        use crate::input::Action as A;
        for (ph, act) in [
            ("{ULT}", A::Ult), ("{SLASH}", A::Slash), ("{SHOOT}", A::Shoot),
            ("{JUMP}", A::Jump), ("{SLIDE}", A::Slide), ("{COLLECT}", A::Collect),
            ("{BUILD}", A::Build), ("{ROLL}", A::Roll), ("{SELECT}", A::SelectNext),
        ] {
            if s.contains(ph) {
                let (lbl, localized) = input.label(act);
                let l = if localized { strings.get(lang, lbl).to_string() } else { lbl.to_string() };
                s = s.replace(ph, &l);
            }
        }
        if b.big {
            let pop = 1.0 + (1.0 - (b.t * 4.0).min(1.0)) * 0.6;
            let st = TextStyle {
                size: 92.0 * pop,
                color: with_alpha(palette::OLD_GOLD, a),
                outline: 6.0,
                outline_color: palette::INK,
                shadow: true,
                align: Align::Center,
                font: FontKind::Title,
            };
            text(assets, &s, 640.0, 330.0, &st);
        } else {
            let y = 250.0 - (b.t * 10.0).min(10.0);
            let wdt = measure(assets, &s, 26.0, FontKind::Body).x + 60.0;
            plaque(
                assets,
                Rect::new(640.0 - wdt * 0.5, y - 34.0, wdt, 50.0),
                0.9 * a,
            );
            text(
                assets,
                &s,
                640.0,
                y,
                &TextStyle::body(26.0, with_alpha(palette::OLD_SNOW, a))
                    .center()
                    .outlined(1.5),
            );
        }
    }
}

/// Touch controls overlay.
pub fn touch_controls(assets: &Assets, input: &Input, w: &World, opacity: f32, t: f32) {
    let s = input.touch_scale;
    let sticks = if input.dual { 2 } else { 1 };
    for (ji, j) in input.joysticks.iter().take(sticks).enumerate() {
    let (base, knob) = if j.id.is_some() {
        (j.origin, j.knob)
    } else {
        (j.rest, j.rest)
    };
    let ja = if j.id.is_some() {
        opacity
    } else {
        opacity * 0.55
    };
    spr(
        assets,
        "ui",
        "joy_base",
        base,
        &Sprite {
            scale: 0.85 * s,
            color: with_alpha(WHITE, ja),
            ..Default::default()
        },
    );
    spr(
        assets,
        "ui",
        "joy_knob",
        knob,
        &Sprite {
            scale: 0.8 * s,
            color: with_alpha(WHITE, ja),
            ..Default::default()
        },
    );
    if input.dual {
        let tag = format!("P{}", ji + 1);
        text(
            assets,
            &tag,
            base.x,
            base.y - 92.0 * s,
            &TextStyle::body(20.0, with_alpha(crate::scenes::gameplay::player_color(ji), ja))
                .center()
                .outlined(1.5),
        );
    }
    }
    for b in &input.buttons {
        if !b.visible {
            continue;
        }
        let press = if b.held { 0.9 } else { 1.0 } + b.flash * 0.08;
        let mut a = opacity;
        if !b.highlight && matches!(b.kind, TouchButton::Collect | TouchButton::Roll) {
            a *= 0.55;
        }
        let r = b.radius * press;
        let sc = r / 80.0;
        spr(
            assets,
            "ui",
            "button",
            b.center,
            &Sprite {
                scale: sc,
                color: with_alpha(
                    if b.held {
                        Color::new(0.85, 0.9, 1.0, 1.0)
                    } else {
                        WHITE
                    },
                    a,
                ),
                ..Default::default()
            },
        );
        let icon_c = with_alpha(WHITE, a);
        let isz = r / 70.0;
        match b.kind {
            TouchButton::Shoot => spr(
                assets,
                "fx",
                "u_projectile",
                b.center,
                &Sprite {
                    scale: 0.62 * isz,
                    color: icon_c,
                    ..Default::default()
                },
            ),
            TouchButton::Jump => spr(
                assets,
                "ui",
                "icon_jump",
                b.center,
                &Sprite {
                    scale: 0.9 * isz,
                    color: icon_c,
                    ..Default::default()
                },
            ),
            TouchButton::Slash => spr(
                assets,
                "fx",
                "slash",
                b.center,
                &Sprite {
                    scale: 0.75 * isz,
                    color: icon_c,
                    ..Default::default()
                },
            ),
            TouchButton::Slide => spr(
                assets,
                "fx",
                "wind",
                b.center,
                &Sprite {
                    scale: 0.45 * isz,
                    color: icon_c,
                    ..Default::default()
                },
            ),
            TouchButton::Collect => spr(
                assets,
                "ui",
                "shovel",
                b.center,
                &Sprite {
                    scale: 0.62 * isz,
                    color: icon_c,
                    ..Default::default()
                },
            ),
            TouchButton::Roll => spr(
                assets,
                "snow",
                "ball_large",
                b.center,
                &Sprite {
                    scale: 0.85 * isz,
                    color: icon_c,
                    ..Default::default()
                },
            ),
            TouchButton::Build => {
                let f = match w.players[(b.owner as usize).min(w.players.len() - 1)].selected {
                    BuildKind::Wall => "wall_full",
                    BuildKind::Tower => "tower_full",
                    BuildKind::Snowman => "snowman",
                };
                spr(
                    assets,
                    "snow",
                    f,
                    b.center + vec2(0.0, 30.0 * isz),
                    &Sprite {
                        scale: 0.3 * isz,
                        color: icon_c,
                        ..Default::default()
                    },
                );
            }
            TouchButton::Select => {
                spr(
                    assets,
                    "fx",
                    "snowflake",
                    b.center,
                    &Sprite {
                        scale: 0.5 * isz,
                        rot: t,
                        color: icon_c,
                        ..Default::default()
                    },
                );
            }
            TouchButton::Ult => {
                let ready = w.ult.ready();
                let charge = w.ult.charge / 100.0;
                spr(
                    assets,
                    "fx",
                    "u_ice_star",
                    b.center,
                    &Sprite {
                        scale: 0.55
                            * isz
                            * if ready {
                                1.0 + 0.1 * (t * 8.0).sin()
                            } else {
                                0.8
                            },
                        rot: t * if ready { 2.0 } else { 0.0 },
                        color: if ready {
                            icon_c
                        } else {
                            with_alpha(Color::new(0.5, 0.5, 0.6, 1.0), a)
                        },
                        ..Default::default()
                    },
                );
                if !ready {
                    draw_arc(
                        b.center.x,
                        b.center.y,
                        24,
                        r * 0.92,
                        -90.0,
                        5.0,
                        360.0 * charge,
                        with_alpha(Color::new(0.62, 0.82, 1.0, 1.0), a),
                    );
                }
            }
            TouchButton::Pause => {
                draw_rectangle(
                    b.center.x - 9.0,
                    b.center.y - 11.0,
                    6.0,
                    22.0,
                    with_alpha(palette::INK, a),
                );
                draw_rectangle(
                    b.center.x + 3.0,
                    b.center.y - 11.0,
                    6.0,
                    22.0,
                    with_alpha(palette::INK, a),
                );
            }
            TouchButton::Skip => {
                draw_triangle(
                    b.center + vec2(-10.0, -12.0),
                    b.center + vec2(-10.0, 12.0),
                    b.center + vec2(4.0, 0.0),
                    with_alpha(palette::INK, a),
                );
                draw_triangle(
                    b.center + vec2(0.0, -12.0),
                    b.center + vec2(0.0, 12.0),
                    b.center + vec2(14.0, 0.0),
                    with_alpha(palette::INK, a),
                );
            }
        }
    }
}
