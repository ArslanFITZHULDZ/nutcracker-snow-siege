//! Animation preview mode: browse every clip in config/animations.json,
//! scrub speed, toggle pivots and flip — for checking the animation set.

use crate::animation::Animator;
use crate::game::Ctx;
use crate::input::Action;
use crate::rendering::{palette, Sprite};
use crate::scenes::SceneCmd;
use crate::ui::{self, TextStyle};
use macroquad::prelude::*;

pub struct PreviewScene {
    names: Vec<String>,
    idx: usize,
    anim: Option<Animator>,
    speed: f32,
    flip: bool,
    pivot: bool,
    last_event: String,
    event_t: f32,
}

impl Default for PreviewScene {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewScene {
    pub fn new() -> PreviewScene {
        PreviewScene {
            names: Vec::new(),
            idx: 0,
            anim: None,
            speed: 1.0,
            flip: false,
            pivot: true,
            last_event: String::new(),
            event_t: 0.0,
        }
    }

    fn zones() -> [Rect; 6] {
        [
            Rect::new(40.0, 620.0, 150.0, 60.0),   // prev
            Rect::new(210.0, 620.0, 150.0, 60.0),  // next
            Rect::new(380.0, 620.0, 150.0, 60.0),  // slower
            Rect::new(550.0, 620.0, 150.0, 60.0),  // faster
            Rect::new(720.0, 620.0, 150.0, 60.0),  // flip
            Rect::new(1090.0, 620.0, 150.0, 60.0), // back
        ]
    }

    pub fn update(&mut self, ctx: &mut Ctx) -> Option<SceneCmd> {
        if self.names.is_empty() {
            let mut n: Vec<String> = ctx.clips.clips.keys().cloned().collect();
            n.sort();
            self.names = n;
        }
        ctx.input.gameplay_touch = false;
        let n = self.names.len().max(1);
        let mut tapped: Option<usize> = None;
        for (i, r) in Self::zones().iter().enumerate() {
            if ctx.input.taps.iter().any(|p| r.contains(*p)) {
                tapped = Some(i);
            }
        }
        let mut change = false;
        if ctx.input.pressed(Action::Right) || ctx.input.pressed(Action::Down) || tapped == Some(1)
        {
            self.idx = (self.idx + 1) % n;
            change = true;
        }
        if ctx.input.pressed(Action::Left) || ctx.input.pressed(Action::Up) || tapped == Some(0) {
            self.idx = (self.idx + n - 1) % n;
            change = true;
        }
        if ctx.input.pressed(Action::Select1) || tapped == Some(2) {
            self.speed = (self.speed * 0.5).max(0.125);
        }
        if ctx.input.pressed(Action::Select2) || tapped == Some(3) {
            self.speed = (self.speed * 2.0).min(4.0);
        }
        if ctx.input.pressed(Action::Shoot) || tapped == Some(4) {
            self.flip = !self.flip;
        }
        if ctx.input.pressed(Action::Select3) {
            self.pivot = !self.pivot;
        }
        if ctx.input.pressed(Action::Back) || ctx.input.pressed(Action::Pause) || tapped == Some(5)
        {
            ctx.click();
            return Some(SceneCmd::Menu);
        }
        if change {
            ctx.click();
            self.anim = None;
        }
        let name = self.names.get(self.idx).cloned().unwrap_or_default();
        let anim = self.anim.get_or_insert_with(|| {
            let mut a = Animator::new(&name);
            a.force(&ctx.clips, &name);
            a
        });
        anim.speed = self.speed;
        let ev = anim.update(&ctx.clips, ctx.dt);
        if anim.finished {
            anim.force(&ctx.clips, &name);
        }
        if let Some(e) = ev.last() {
            self.last_event = e.clone();
            self.event_t = 0.6;
        }
        self.event_t = (self.event_t - ctx.dt).max(0.0);
        None
    }

    pub fn draw(&mut self, ctx: &mut Ctx) {
        ctx.renderer.warmth = 0.0;
        ctx.renderer.frost = 0.0;
        ctx.renderer.desaturate = 0.0;
        ctx.renderer.begin_ui();
        let a = &ctx.assets;
        draw_rectangle(0.0, 0.0, 1280.0, 720.0, palette::OLD_SNOW);
        // checker floor
        for i in 0..32 {
            let c = if i % 2 == 0 {
                palette::ICE_FOG
            } else {
                Color::new(0.68, 0.76, 0.82, 1.0)
            };
            draw_rectangle(i as f32 * 40.0, 540.0, 40.0, 40.0, c);
        }
        let ground = vec2(640.0, 540.0);
        draw_line(0.0, ground.y, 1280.0, ground.y, 3.0, palette::INK);
        let name = self.names.get(self.idx).cloned().unwrap_or_default();
        let mut info = String::new();
        if let Some(anim) = &self.anim {
            if let Some((atlas, frame)) = anim.frame_name(&ctx.clips) {
                let scale = if atlas == "king" {
                    0.55
                } else if atlas == "mice" {
                    1.4
                } else {
                    1.0
                };
                if let Some((tex, f)) = a.frame(atlas, frame) {
                    crate::rendering::draw_frame(
                        tex,
                        &f,
                        ground,
                        &Sprite {
                            scale,
                            flip: self.flip,
                            ..Default::default()
                        },
                    );
                    if self.pivot {
                        let sz = crate::rendering::frame_size(
                            &f,
                            &Sprite {
                                scale,
                                ..Default::default()
                            },
                        );
                        let x0 = ground.x
                            - f.pivot.x * f.scale * scale * if self.flip { -1.0 } else { 1.0 };
                        let y0 = ground.y - f.pivot.y * f.scale * scale;
                        let x0 = if self.flip { x0 - sz.x } else { x0 };
                        draw_rectangle_lines(x0, y0, sz.x, sz.y, 2.0, palette::RED_COAT);
                        draw_circle(ground.x, ground.y, 6.0, palette::RED_COAT);
                    }
                }
                let clip = ctx.clips.get(&name);
                let total = clip.map(|c| c.frames.len()).unwrap_or(0);
                info = format!(
                    "{atlas}/{frame}   frame {}/{}   x{:.2}",
                    anim.frame + 1,
                    total,
                    self.speed
                );
                if let Some(c) = clip {
                    info.push_str(&format!(
                        "   {} fps  {}",
                        c.fps,
                        if c.looped { "loop" } else { "once" }
                    ));
                }
            } else {
                info = "missing frames".into();
            }
        }
        ui::text(a, &ctx.tr("preview"), 640.0, 70.0, &TextStyle::title(52.0));
        ui::text(
            a,
            &format!("{} / {}   {}", self.idx + 1, self.names.len(), name),
            640.0,
            120.0,
            &TextStyle::body(30.0, palette::INK).center(),
        );
        ui::text(
            a,
            &info,
            640.0,
            160.0,
            &TextStyle::body(20.0, palette::WINTER_NIGHT).center(),
        );
        if self.event_t > 0.0 {
            ui::text(
                a,
                &format!("event: {}", self.last_event),
                640.0,
                200.0,
                &TextStyle::body(24.0, palette::RED_COAT).center(),
            );
        }
        let labels = ["◀", "▶", "×½", "×2", "⇄", &ctx.tr("back")];
        for (i, r) in Self::zones().iter().enumerate() {
            ui::button(a, &ctx.input, *r, labels[i], false, ctx.time);
        }
        if !ctx.input.show_touch() {
            ui::text(
                a,
                "← → clip   1/2 speed   J flip   3 pivot   Esc back",
                640.0,
                600.0,
                &TextStyle::body(18.0, palette::INK).center(),
            );
        }
    }
}
