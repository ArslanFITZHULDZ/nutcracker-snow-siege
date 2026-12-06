//! The Nutcracker: movement (acceleration, ice inertia, coyote time, jump
//! buffer), snowball shooting with recoil, sabre, slide, snow gathering,
//! building and snowball rolling, damage and the state animations.

use crate::animation::{Animator, ClipLibrary, Spring, Squash};
use crate::config::Balance;
use crate::input::{Action, PlayerCmd};
use crate::physics::{approach, Aabb, Body};
use crate::projectiles::{ProjKind, Projectile, Team};
use crate::world::{BuildKind, World};
use macroquad::prelude::*;

pub const HERO_SCALE: f32 = 0.78;
/// Seconds before a downed co-op hero gets up at the castle by themselves.
pub const RESPAWN_TIME: f32 = 9.0;
/// Seconds a teammate must stand next to a downed hero to revive them.
pub const REVIVE_TIME: f32 = 1.4;
pub const REVIVE_RANGE: f32 = 95.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PState {
    Normal,
    Slide,
    Slash,
    Build,
    Hurt,
    Stun,
    Dead,
    Victory,
    Ultimate,
}

pub struct Player {
    /// index in `World::players` (0 = player one)
    pub slot: usize,
    /// driven by the computer partner instead of a person
    pub ai: bool,
    /// skin: 0 Nutcracker, 1 Santa, 2 Marie, 3 Caramel Cadet
    pub character: u8,
    /// seconds a teammate has spent next to this downed hero
    pub revive_t: f32,
    /// seconds since the last hit (AI partners watch this)
    pub since_hurt: f32,
    pub revives: u32,
    pub body: Body,
    pub facing: f32,
    pub hp: i32,
    pub invuln: f32,
    pub snow: f32,
    pub coyote: f32,
    pub jump_buf: f32,
    pub jump_held: bool,
    pub shot_cd: f32,
    pub slash_cd: f32,
    pub slide_cd: f32,
    pub state: PState,
    pub state_t: f32,
    pub anim: Animator,
    pub squash: Squash,
    pub hat: Spring,
    pub selected: BuildKind,
    pub collecting: bool,
    pub pushing: Option<usize>,
    pub step_acc: f32,
    pub flash: f32,
    pub recoil_kick: f32,
    pub collect_sfx: f32,
    // tutorial telemetry
    pub moved: f32,
    pub jumps: u32,
    pub slides_on_ice: u32,
    pub collected: f32,
    pub thrown: u32,
    pub built: u32,
    pub launched: u32,
    pub no_snow_warned: f32,
    pub slash_hit_done: bool,
    pub build_pending: Option<(BuildKind, f32)>,
}

impl Player {
    pub fn new(
        bal: &Balance,
        clips: &ClipLibrary,
        pos: Vec2,
        slot: usize,
        character: u8,
        ai: bool,
    ) -> Player {
        let mut anim = Animator::new("hero_idle");
        anim.force(clips, "hero_idle");
        Player {
            slot,
            ai,
            character,
            revive_t: 0.0,
            since_hurt: 99.0,
            revives: 0,
            body: Body::new(pos, 54.0, 130.0),
            facing: 1.0,
            hp: bal.player.max_hp,
            invuln: 0.0,
            snow: bal.player.start_snow,
            coyote: 0.0,
            jump_buf: 0.0,
            jump_held: false,
            shot_cd: 0.0,
            slash_cd: 0.0,
            slide_cd: 0.0,
            state: PState::Normal,
            state_t: 0.0,
            anim,
            squash: Squash::default(),
            hat: Spring::default(),
            selected: BuildKind::Wall,
            collecting: false,
            pushing: None,
            step_acc: 0.0,
            flash: 0.0,
            recoil_kick: 0.0,
            collect_sfx: 0.0,
            moved: 0.0,
            jumps: 0,
            slides_on_ice: 0,
            collected: 0.0,
            thrown: 0,
            built: 0,
            launched: 0,
            no_snow_warned: 0.0,
            slash_hit_done: false,
            build_pending: None,
        }
    }

    pub fn dead_done(&self) -> bool {
        self.state == PState::Dead && self.state_t > 2.2
    }

    pub fn alive(&self) -> bool {
        self.state != PState::Dead
    }

    pub fn hurtbox(&self) -> Aabb {
        let h = if self.state == PState::Slide {
            70.0
        } else {
            self.body.h
        };
        Aabb::from_feet(self.body.pos, self.body.w, h)
    }

    /// Hand position for projectiles.
    pub fn hand(&self) -> Vec2 {
        self.body.pos + vec2(self.facing * 58.0, -88.0)
    }

    fn set_state(&mut self, s: PState) {
        self.state = s;
        self.state_t = 0.0;
    }
}

impl World {
    pub fn update_player(&mut self, pi: usize, input: &PlayerCmd, dt: f32) {
        let pc = self.bal.player.clone();
        let in_ult = self.ult.active && self.ult.owner == pi;
        if self.players[pi].alive() && !in_ult && self.outcome.is_none() {
            self.players[pi].snow = (self.players[pi].snow + pc.passive_snow_rate * dt).min(pc.max_snow);
        }
        let g = self.ground();
        let clips = self.clips.clone();
        {
            let p = &mut self.players[pi];
            p.state_t += dt;
            p.since_hurt += dt;
            p.invuln = (p.invuln - dt).max(0.0);
            p.shot_cd = (p.shot_cd - dt).max(0.0);
            p.slash_cd = (p.slash_cd - dt).max(0.0);
            p.slide_cd = (p.slide_cd - dt).max(0.0);
            p.flash = (p.flash - dt * 6.0).max(0.0);
            p.recoil_kick = (p.recoil_kick - dt * 8.0).max(0.0);
            p.no_snow_warned = (p.no_snow_warned - dt).max(0.0);
            p.squash.update(dt);
        }

        if self.outcome == Some(crate::world::Outcome::Victory) {
            let p = &mut self.players[pi];
            if !p.alive() {
                // the sunrise wakes a downed partner for the celebration
                p.hp = 1;
                p.set_state(PState::Normal);
            }
            if p.state != PState::Victory {
                p.set_state(PState::Victory);
                p.anim.force(&clips, "hero_victory");
            }
            // victory hops
            if p.body.on_ground && p.state_t > 0.4 {
                p.body.vel.y = -620.0;
                p.body.on_ground = false;
                p.squash.kick(0.3);
                p.state_t = 0.0;
            }
            p.body.vel.x = approach(p.body.vel.x, 0.0, 2000.0 * dt);
            let plats = self.platforms.clone();
            let r = self.players[pi].body.step(
                dt,
                self.bal.world.gravity,
                g,
                60.0,
                self.bal.world.width - 60.0,
                &plats,
            );
            if r.landed {
                self.players[pi].squash.kick(-0.25);
            }
            self.players[pi].anim.update(&clips, dt);
            return;
        }

        if in_ult {
            let p = &mut self.players[pi];
            if p.state != PState::Ultimate {
                p.set_state(PState::Ultimate);
                p.pushing = None;
                p.collecting = false;
            }
            p.body.vel.x = approach(p.body.vel.x, 0.0, 3000.0 * dt);
            let plats = self.platforms.clone();
            self.players[pi].body.step(
                dt,
                self.bal.world.gravity,
                g,
                60.0,
                self.bal.world.width - 60.0,
                &plats,
            );
            return;
        } else if self.players[pi].state == PState::Ultimate {
            self.players[pi].set_state(PState::Normal);
        }

        let state = self.players[pi].state;
        match state {
            PState::Dead => {
                if self.try_revive(pi, dt) {
                    return;
                }
                let p = &mut self.players[pi];
                p.body.vel.x = approach(p.body.vel.x, 0.0, 900.0 * dt);
                let plats = self.platforms.clone();
                self.players[pi].body.step(
                    dt,
                    self.bal.world.gravity,
                    g,
                    60.0,
                    self.bal.world.width - 60.0,
                    &plats,
                );
                self.players[pi].anim.play(&clips, "hero_death");
                self.players[pi].anim.update(&clips, dt);
                return;
            }
            PState::Hurt | PState::Stun => {
                let limit = if state == PState::Hurt { 0.38 } else { 1.0 };
                let p = &mut self.players[pi];
                p.body.vel.x = approach(p.body.vel.x, 0.0, 1400.0 * dt);
                if p.state_t > limit && p.body.on_ground {
                    p.set_state(PState::Normal);
                }
            }
            _ => {}
        }

        if input.pressed(Action::Ult) && self.try_ultimate(pi) {
            self.duck = true;
            return;
        }
        let can_act = matches!(self.players[pi].state, PState::Normal);
        let on_ice = self.players[pi].body.on_ground
            && self.players[pi].body.platform.is_none()
            && self.is_on_ice(self.players[pi].body.pos.x);

        // ------------------------------------------------ building selection
        if input.pressed(Action::Select1) {
            self.players[pi].selected = BuildKind::Wall;
        }
        if input.pressed(Action::Select2) {
            self.players[pi].selected = BuildKind::Tower;
        }
        if input.pressed(Action::Select3) {
            self.players[pi].selected = BuildKind::Snowman;
        }
        if input.pressed(Action::SelectNext) {
            self.players[pi].selected = self.players[pi].selected.next();
            self.sound("click", 0.6);
        }

        // ------------------------------------------------ horizontal movement
        let mx = input.move_x;
        {
            let p = &mut self.players[pi];
            let mut target = mx * pc.run_speed;
            if p.collecting {
                target *= 0.0;
            }
            if p.pushing.is_some() {
                target *= 0.8;
            }
            if matches!(p.state, PState::Build) {
                target = 0.0;
            }
            if matches!(p.state, PState::Slash) && p.body.on_ground {
                target *= 0.35;
            }
            let moving_input = mx.abs() > 0.05;
            match p.state {
                PState::Normal | PState::Slash | PState::Build => {
                    let (acc, dec) = if !p.body.on_ground {
                        (pc.air_accel, pc.air_accel * 0.6)
                    } else if on_ice {
                        (pc.ice_accel, pc.ice_decel)
                    } else {
                        (pc.accel, pc.decel)
                    };
                    if moving_input {
                        let same_dir = p.body.vel.x * target > 0.0;
                        let a = if same_dir || p.body.vel.x == 0.0 {
                            acc
                        } else {
                            dec.max(acc)
                        };
                        p.body.vel.x = approach(p.body.vel.x, target, a * dt);
                    } else {
                        p.body.vel.x = approach(p.body.vel.x, 0.0, dec * dt);
                    }
                    if moving_input && !matches!(p.state, PState::Slash) && p.pushing.is_none() {
                        p.facing = mx.signum();
                    } else if moving_input && p.pushing.is_some() {
                        p.facing = mx.signum();
                    }
                }
                PState::Slide => {
                    let fr = if on_ice { 60.0 } else { 900.0 };
                    p.body.vel.x = approach(p.body.vel.x, 0.0, fr * dt);
                    let min_t = if on_ice {
                        pc.slide_time * 2.2
                    } else {
                        pc.slide_time
                    };
                    if (p.state_t > min_t && !on_ice)
                        || p.body.vel.x.abs() < 120.0
                        || (p.state_t > 1.6)
                    {
                        p.set_state(PState::Normal);
                        p.slide_cd = pc.slide_cooldown;
                    }
                }
                _ => {}
            }
            p.moved += (p.body.vel.x * dt).abs();
        }

        // ------------------------------------------------ jumping
        {
            let p = &mut self.players[pi];
            if p.body.on_ground {
                p.coyote = pc.coyote_time;
            } else {
                p.coyote = (p.coyote - dt).max(0.0);
            }
            if input.pressed(Action::Jump) {
                p.jump_buf = pc.jump_buffer;
            } else {
                p.jump_buf = (p.jump_buf - dt).max(0.0);
            }
        }
        let jump_ok = matches!(
            self.players[pi].state,
            PState::Normal | PState::Slide | PState::Slash
        );
        if jump_ok && self.players[pi].jump_buf > 0.0 && self.players[pi].coyote > 0.0 {
            let drop = input.move_y > 0.5 && self.players[pi].body.platform.is_some();
            let p = &mut self.players[pi];
            p.jump_buf = 0.0;
            p.coyote = 0.0;
            if drop {
                p.body.drop_through = 0.25;
                p.body.on_ground = false;
                p.body.vel.y = 60.0;
            } else {
                p.body.vel.y = -pc.jump_speed;
                p.body.on_ground = false;
                p.jump_held = true;
                p.squash.kick(0.38);
                p.jumps += 1;
                if p.state == PState::Slide {
                    // slide-jump keeps momentum
                    p.set_state(PState::Normal);
                    p.slide_cd = pc.slide_cooldown;
                }
                if p.pushing.is_some() {
                    p.pushing = None;
                }
                let pos = p.body.pos;
                self.particles.snow_burst(pos, 8, 260.0, g);
                self.sound("jump", 0.7);
            }
        }
        {
            let p = &mut self.players[pi];
            if p.jump_held && !input.down(Action::Jump) {
                p.jump_held = false;
                if p.body.vel.y < 0.0 {
                    p.body.vel.y *= pc.jump_cut;
                }
            }
            if p.body.vel.y >= 0.0 {
                p.jump_held = false;
            }
        }

        // ------------------------------------------------ slide
        if can_act
            && input.pressed(Action::Slide)
            && self.players[pi].body.on_ground
            && self.players[pi].slide_cd <= 0.0
            && self.players[pi].pushing.is_none()
        {
            let p = &mut self.players[pi];
            if mx.abs() > 0.1 {
                p.facing = mx.signum();
            }
            let bonus = if on_ice { pc.slide_ice_bonus } else { 1.0 };
            p.body.vel.x = p.facing * pc.slide_speed * bonus;
            p.set_state(PState::Slide);
            p.invuln = p.invuln.max(0.28);
            p.squash.kick(-0.3);
            p.collecting = false;
            if on_ice {
                p.slides_on_ice += 1;
            }
            self.sound("slide", 0.9);
        }

        // ------------------------------------------------ collect snow
        if input.pressed(Action::Collect) && self.try_karaganda_egg(pi) {
            return;
        }
        let want_collect = input.down(Action::Collect)
            && self.players[pi].body.on_ground
            && matches!(self.players[pi].state, PState::Normal)
            && self.players[pi].pushing.is_none();
        let mut collecting = false;
        if want_collect {
            let px = self.players[pi].body.pos.x;
            let range = pc.collect_range;
            if let Some(d) = self
                .drifts
                .iter_mut()
                .filter(|d| (d.x - px).abs() < range + d.radius() && d.amount > 0.5)
                .min_by(|a, b| (a.x - px).abs().partial_cmp(&(b.x - px).abs()).unwrap())
            {
                let room = pc.max_snow - self.players[pi].snow;
                if room > 0.01 {
                    let take = (pc.collect_rate * dt).min(d.amount).min(room);
                    d.amount -= take;
                    d.shake = 1.0;
                    let dpos = vec2(d.x, g - 20.0);
                    self.players[pi].snow += take;
                    self.players[pi].collected += take;
                    self.ult.charge =
                        (self.ult.charge + take * self.bal.ultimate.charge_per_snow).min(100.0);
                    collecting = true;
                    if rand::gen_range(0.0, 1.0) < 0.5 {
                        let hp = self.players[pi].hand();
                        self.particles.spawn(crate::particles::Particle {
                            pos: dpos + vec2(rand::gen_range(-20.0, 20.0), -10.0),
                            vel: (hp - dpos) * 2.2 + vec2(0.0, -200.0),
                            life: 0.4,
                            max_life: 0.4,
                            sprite: "clump",
                            size: rand::gen_range(0.25, 0.45),
                            gravity: 700.0,
                            front: true,
                            ..Default::default()
                        });
                    }
                    self.players[pi].facing = if d_x_sign(dpos.x, px) != 0.0 {
                        d_x_sign(dpos.x, px)
                    } else {
                        self.players[pi].facing
                    };
                    self.players[pi].collect_sfx -= dt;
                    if self.players[pi].collect_sfx <= 0.0 {
                        self.players[pi].collect_sfx = 0.28;
                        self.sound("collect", 0.6);
                    }
                }
            }
        }
        self.players[pi].collecting = collecting;

        // ------------------------------------------------ shooting
        if input.down(Action::Shoot)
            && matches!(self.players[pi].state, PState::Normal)
            && self.players[pi].shot_cd <= 0.0
            && self.players[pi].pushing.is_none()
            && !collecting
        {
            if self.players[pi].snow >= pc.shot_cost {
                let p = &mut self.players[pi];
                p.snow -= pc.shot_cost;
                p.shot_cd = pc.shot_cooldown;
                p.thrown += 1;
                p.recoil_kick = 1.0;
                if p.body.on_ground {
                    p.body.vel.x -= p.facing * pc.recoil;
                }
                p.anim.play_ex(&clips, "hero_shoot", true);
                let hand = p.hand();
                let dir = p.facing;
                self.stats.shots += 1;
                self.projectiles.push(Projectile::new(
                    hand,
                    vec2(dir * pc.shot_speed, rand::gen_range(-30.0, 10.0)),
                    ProjKind::Snowball,
                    Team::Ally,
                    pc.shot_damage,
                ));
                self.particles
                    .puff(hand + vec2(dir * 18.0, 0.0), 0.35, true);
                self.sound("shoot", 0.55);
            } else if self.players[pi].no_snow_warned <= 0.0 {
                self.players[pi].no_snow_warned = 1.5;
                self.banner("not_enough_snow", "", 1.4, false);
                self.sound("click", 0.8);
                self.hint("hint_sword");
            }
        }

        // ------------------------------------------------ sabre
        if input.pressed(Action::Slash)
            && matches!(self.players[pi].state, PState::Normal | PState::Slide)
            && self.players[pi].slash_cd <= 0.0
        {
            let p = &mut self.players[pi];
            if mx.abs() > 0.1 {
                p.facing = mx.signum();
            }
            p.pushing = None;
            p.set_state(PState::Slash);
            p.slash_cd = pc.slash_cooldown;
            p.slash_hit_done = false;
            p.anim.force(&clips, "hero_slash");
            p.squash.kick(0.15);
        }
        if self.players[pi].state == PState::Slash && self.players[pi].state_t > 0.32 {
            self.players[pi].set_state(PState::Normal);
        }

        // ------------------------------------------------ build
        if input.pressed(Action::Build)
            && can_act
            && self.players[pi].body.on_ground
            && self.players[pi].pushing.is_none()
        {
            let kind = self.players[pi].selected;
            let cost = self.build_cost(kind);
            let x = self.build_target_x(pi);
            if self.players[pi].snow < cost {
                self.banner("not_enough_snow", "", 1.4, false);
                self.sound("click", 0.8);
            } else if !self.can_build_at(pi, kind, x) {
                self.banner("cant_build", "", 1.4, false);
                self.sound("click", 0.8);
            } else {
                let p = &mut self.players[pi];
                p.snow -= cost;
                p.set_state(PState::Build);
                p.build_pending = Some((kind, x));
                p.anim.force(&clips, "hero_build");
                p.body.vel.x = 0.0;
            }
        }
        if self.players[pi].state == PState::Build && self.players[pi].state_t > 0.3 {
            self.players[pi].set_state(PState::Normal);
        }

        // ------------------------------------------------ roll a snowball
        if input.pressed(Action::Roll)
            && can_act
            && self.players[pi].body.on_ground
            && self.players[pi].pushing.is_none()
        {
            if self.players[pi].snow >= self.bal.snow.roll_cost {
                self.players[pi].snow -= self.bal.snow.roll_cost;
                let idx = self.start_roll(pi);
                self.players[pi].pushing = Some(idx);
                self.sound("crunch", 0.7);
            } else {
                self.banner("not_enough_snow", "", 1.4, false);
                self.sound("click", 0.8);
            }
        }
        if let Some(i) = self.players[pi].pushing {
            let release = !input.down(Action::Roll)
                || !self.players[pi].body.on_ground
                || self.players[pi].state != PState::Normal;
            if release || i >= self.rolls.len() {
                if i < self.rolls.len() {
                    self.launch_roll(pi, i);
                    self.players[pi].launched += 1;
                    self.stats.rolls += 1;
                }
                self.players[pi].pushing = None;
            }
        }

        // ------------------------------------------------ physics
        let plats = self.platforms.clone();
        let res = self.players[pi].body.step(
            dt,
            self.bal.world.gravity,
            g,
            60.0,
            self.bal.world.width - 60.0,
            &plats,
        );
        if res.landed {
            let impact = res.impact_speed;
            let p = &mut self.players[pi];
            p.squash.kick(-(impact / 2400.0).clamp(0.12, 0.4));
            if impact > 650.0 && p.state == PState::Normal {
                p.anim.play_ex(&clips, "hero_land", true);
            }
            let pos = p.body.pos;
            self.particles.snow_burst(
                pos,
                if impact > 700.0 { 12 } else { 5 },
                impact * 0.35,
                pos.y,
            );
            self.sound("land", (impact / 1200.0).clamp(0.3, 1.0));
        }

        // footprints and running snow
        {
            let p = &self.players[pi];
            if p.body.on_ground && p.body.platform.is_none() && p.body.vel.x.abs() > 60.0 {
                let x = p.body.pos.x;
                let vx = p.body.vel.x;
                let sliding = p.state == PState::Slide;
                let ice = on_ice;
                self.players[pi].step_acc += vx.abs() * dt;
                if sliding {
                    let pos = self.players[pi].body.pos;
                    for _ in 0..2 {
                        self.particles
                            .trail(pos + vec2(-vx.signum() * 20.0, 0.0), vec2(-vx * 0.2, 0.0));
                    }
                } else if self.players[pi].step_acc > 46.0 {
                    self.players[pi].step_acc = 0.0;
                    if !ice {
                        self.add_footprint(x, vx.signum());
                    }
                    let pos = self.players[pi].body.pos;
                    self.particles.trail(pos, vec2(-vx * 0.1, 0.0));
                }
            }
        }

        // ------------------------------------------------ animation
        self.select_player_anim(pi, dt);
        let events = self.players[pi].anim.update(&clips, dt);
        for e in events {
            match e.as_str() {
                "step" => self.sound("step", 0.35),
                "hit" => self.player_slash_hit(pi),
                "place" => {
                    if let Some((kind, x)) = self.players[pi].build_pending.take() {
                        self.place_structure(pi, kind, x);
                        self.players[pi].built += 1;
                    }
                }
                _ => {}
            }
        }
        // a build that was interrupted still lands
        if self.players[pi].state != PState::Build {
            if let Some((kind, x)) = self.players[pi].build_pending.take() {
                self.place_structure(pi, kind, x);
                self.players[pi].built += 1;
            }
        }
        // hat / feather spring
        let p = &mut self.players[pi];
        let target = -p.body.vel.x * 0.02 - p.body.vel.y * 0.004 * p.facing;
        p.hat.update(target, 90.0, 9.0, dt);
    }

    fn select_player_anim(&mut self, pi: usize, _dt: f32) {
        let clips = self.clips.clone();
        let p = &mut self.players[pi];
        let clip = match p.state {
            PState::Dead => "hero_death",
            PState::Hurt => "hero_hurt",
            PState::Stun => "hero_stun",
            PState::Slide => "hero_slide",
            PState::Slash => "hero_slash",
            PState::Build => "hero_build",
            PState::Victory => "hero_victory",
            PState::Ultimate => return,
            PState::Normal => {
                if !p.body.on_ground {
                    if p.body.vel.y < 120.0 {
                        "hero_jump"
                    } else {
                        "hero_fall"
                    }
                } else if p.pushing.is_some() {
                    "hero_roll"
                } else if p.collecting {
                    "hero_collect"
                } else if p.body.vel.x.abs() > 45.0 {
                    "hero_run"
                } else {
                    "hero_idle"
                }
            }
        };
        p.anim.speed = if clip == "hero_run" {
            (p.body.vel.x.abs() / 360.0).clamp(0.5, 1.4)
        } else {
            1.0
        };
        p.anim.play(&clips, clip);
    }

    pub fn hurt_player(&mut self, pi: usize, dmg: i32, from_x: f32, stun: bool) {
        let p = &mut self.players[pi];
        let in_ult = self.ult.active && self.ult.owner == pi;
        if p.invuln > 0.0 || !p.alive() || in_ult || self.outcome.is_some() || dmg <= 0 {
            return;
        }
        p.since_hurt = 0.0;
        p.hp -= dmg;
        p.flash = 1.0;
        p.pushing = None;
        p.collecting = false;
        p.build_pending = None;
        self.stats.damage_taken += dmg as u32;
        let dir = if p.body.pos.x >= from_x { 1.0 } else { -1.0 };
        p.body.vel = vec2(dir * 380.0, -430.0);
        p.body.on_ground = false;
        let clips = self.clips.clone();
        if p.hp <= 0 {
            p.hp = 0;
            p.revive_t = 0.0;
            p.set_state(PState::Dead);
            p.anim.force(&clips, "hero_death");
            self.cam.add_trauma(0.7);
            self.cam.hit_stop(0.18);
            self.sound("hurt", 1.0);
            if self.players.len() > 1 && self.players.iter().any(|q| q.alive()) {
                let key = if pi == 0 { "p1_down" } else { "p2_down" };
                self.banner(key, "", 2.5, false);
            }
            return;
        }
        p.invuln = self.bal.player.invuln_time;
        if stun {
            p.set_state(PState::Stun);
            p.anim.force(&clips, "hero_stun");
        } else {
            p.set_state(PState::Hurt);
            p.anim.force(&clips, "hero_hurt");
        }
        self.cam.add_trauma(0.45);
        self.cam.hit_stop(0.07);
        self.sound("hurt", 0.9);
        let pos = self.players[pi].body.pos - vec2(0.0, 70.0);
        self.particles.puff(pos, 0.6, true);
    }

    /// A downed hero in co-op gets back up when a teammate stands next to them
    /// for a moment, or by themselves after `RESPAWN_TIME` at the castle gate.
    /// Returns true if the hero is back on their feet.
    fn try_revive(&mut self, pi: usize, dt: f32) -> bool {
        if self.players.len() < 2 || self.outcome.is_some() {
            return false;
        }
        let me = self.players[pi].body.pos;
        let helper = self
            .players
            .iter()
            .enumerate()
            .any(|(j, q)| j != pi && q.alive() && q.body.on_ground && (q.body.pos.x - me.x).abs() < REVIVE_RANGE);
        let anyone_alive = self.players.iter().enumerate().any(|(j, q)| j != pi && q.alive());
        if !anyone_alive {
            return false;
        }
        let p = &mut self.players[pi];
        if helper && p.state_t > 0.8 {
            p.revive_t += dt;
        } else {
            p.revive_t = (p.revive_t - dt * 0.5).max(0.0);
        }
        let by_friend = p.revive_t >= REVIVE_TIME;
        let by_timer = p.state_t >= RESPAWN_TIME;
        if !by_friend && !by_timer {
            return false;
        }
        let pc = self.bal.player.clone();
        let g = self.ground();
        let clips = self.clips.clone();
        let castle = self.bal.world.castle_x;
        let p = &mut self.players[pi];
        p.hp = (pc.max_hp / 2).max(1);
        p.invuln = 2.5;
        p.revive_t = 0.0;
        p.revives += 1;
        p.snow = p.snow.max(pc.start_snow * 0.5);
        if by_timer && !by_friend {
            p.body.pos = vec2(castle + 240.0, g);
        }
        p.body.vel = vec2(0.0, -380.0);
        p.body.on_ground = false;
        p.body.platform = None;
        p.pushing = None;
        p.collecting = false;
        p.build_pending = None;
        p.set_state(PState::Normal);
        p.anim.force(&clips, "hero_jump");
        p.squash.kick(0.35);
        let pos = p.body.pos;
        self.particles.snow_burst(pos, 14, 380.0, g);
        for _ in 0..6 {
            self.particles
                .sparkle(pos - vec2(0.0, 80.0), crate::rendering::palette::OLD_GOLD);
        }
        self.magic_bursts.push((pos - vec2(0.0, 80.0), 0.0));
        self.sound("fanfare", 0.6);
        let key = if pi == 0 { "p1_back" } else { "p2_back" };
        self.banner(key, "", 2.0, false);
        true
    }

    fn add_footprint(&mut self, x: f32, dir: f32) {
        if self.footprints.len() >= 60 {
            self.footprints.remove(0);
        }
        let n = self.footprints.len();
        let off = if n % 2 == 0 { -6.0 } else { 6.0 };
        self.footprints.push(crate::snow::Footprint {
            x: x + off * 0.3,
            y_off: off * 0.4,
            age: 0.0,
            dir,
        });
    }
}

fn d_x_sign(a: f32, b: f32) -> f32 {
    if (a - b).abs() < 4.0 {
        0.0
    } else {
        (a - b).signum()
    }
}
