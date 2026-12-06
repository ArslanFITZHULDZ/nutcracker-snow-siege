//! Results card shown after victory or defeat.

use crate::game::Ctx;
use crate::input::Action;
use crate::rendering::{palette, with_alpha};
use crate::ui::{self, TextStyle};
use crate::world::{Outcome, World};
use macroquad::prelude::*;

pub fn final_score(w: &World) -> u32 {
    let castle = (w.castle_hp / w.bal.castle.max_hp).clamp(0.0, 1.0);
    let won = w.outcome == Some(Outcome::Victory);
    let time_bonus = if won {
        (600.0 - w.waves.total_time).max(0.0) as u32 * 5
    } else {
        0
    };
    w.stats.score
        + (castle * 1000.0) as u32 * won as u32
        + time_bonus
        + w.players.iter().map(|p| p.hp.max(0) as u32).sum::<u32>() / w.players.len().max(1) as u32 * 150 * won as u32
}

pub fn grade(w: &World) -> &'static str {
    if w.outcome != Some(Outcome::Victory) {
        return "C";
    }
    let castle = w.castle_hp / w.bal.castle.max_hp;
    let hp = w.players.iter().map(|p| p.hp.max(0) as f32).sum::<f32>()
        / (w.players.len().max(1) as f32 * w.bal.player.max_hp as f32);
    let k = castle * 0.6 + hp * 0.4;
    if k > 0.85 {
        "S"
    } else if k > 0.6 {
        "A"
    } else if k > 0.35 {
        "B"
    } else {
        "C"
    }
}

fn rect(i: usize) -> Rect {
    Rect::new(380.0 + i as f32 * 280.0, 560.0, 240.0, 58.0)
}

/// Returns Some(0) = restart, Some(1) = menu.
pub fn update(ctx: &mut Ctx, sel: &mut usize) -> Option<usize> {
    if ctx.input.pressed(Action::Left) || ctx.input.pressed(Action::Up) {
        *sel = 0;
        ctx.click();
    }
    if ctx.input.pressed(Action::Right) || ctx.input.pressed(Action::Down) {
        *sel = 1;
        ctx.click();
    }
    for i in 0..2 {
        if ctx.input.taps.iter().any(|p| rect(i).contains(*p)) {
            ctx.click();
            return Some(i);
        }
        if rect(i).contains(ctx.input.pointer) && ctx.input.device == crate::input::Device::Keyboard
        {
            *sel = i;
        }
    }
    if ctx.input.pressed(Action::Confirm) || ctx.input.pressed(Action::Jump) {
        ctx.click();
        return Some(*sel);
    }
    None
}

pub fn draw(ctx: &Ctx, w: &World, sel: usize, record: bool) {
    let a = &ctx.assets;
    let t = ctx.time;
    draw_rectangle(0.0, 0.0, 1280.0, 720.0, Color::new(0.05, 0.07, 0.1, 0.45));
    ui::panel(a, Rect::new(300.0, 60.0, 680.0, 600.0), 0.98);
    let won = w.outcome == Some(Outcome::Victory);
    let title = if won {
        ctx.tr("victory")
    } else {
        ctx.tr("defeat")
    };
    let mut st = TextStyle::title(64.0);
    if !won {
        st.color = Color::new(0.55, 0.75, 0.95, 1.0);
    }
    ui::text(a, &title, 640.0, 150.0, &st);
    let time = w.waves.total_time;
    let rows = [
        (
            "time",
            format!("{}:{:02}", (time / 60.0) as u32, (time % 60.0) as u32),
        ),
        ("kills", w.stats.kills.to_string()),
        ("built", w.stats.built.to_string()),
        (
            "castle_left",
            format!(
                "{:.0}%",
                (w.castle_hp / w.bal.castle.max_hp * 100.0).max(0.0)
            ),
        ),
        ("score", final_score(w).to_string()),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = 220.0 + i as f32 * 50.0;
        ui::text(
            a,
            &ctx.tr(k),
            380.0,
            y,
            &TextStyle::body(26.0, palette::INK),
        );
        ui::text(
            a,
            v,
            760.0,
            y,
            &TextStyle::body(26.0, palette::RED_COAT).right(),
        );
    }
    // grade stamp
    let g = grade(w);
    let c = vec2(860.0, 330.0);
    let rot = -0.2 + (t * 2.0).sin() * 0.02;
    draw_poly_lines(c.x, c.y, 24, 70.0, rot.to_degrees(), 6.0, palette::RED_COAT);
    ui::text(
        a,
        &ctx.tr("grade"),
        c.x,
        c.y - 30.0,
        &TextStyle::body(16.0, palette::RED_COAT).center(),
    );
    ui::text(
        a,
        g,
        c.x,
        c.y + 34.0,
        &TextStyle {
            size: 72.0,
            color: palette::RED_COAT,
            ..TextStyle::title(72.0)
        },
    );
    if record {
        let pulse = 0.7 + 0.3 * (t * 5.0).sin().abs();
        ui::text(
            a,
            &ctx.tr("new_record"),
            640.0,
            510.0,
            &TextStyle::body(28.0, with_alpha(palette::OLD_GOLD, pulse))
                .center()
                .outlined(2.0),
        );
    }
    ui::button(a, &ctx.input, rect(0), &ctx.tr("restart"), sel == 0, t);
    ui::button(a, &ctx.input, rect(1), &ctx.tr("to_menu"), sel == 1, t);
}
