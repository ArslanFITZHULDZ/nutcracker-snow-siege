//! Computer partner («ИИ-напарник»).
//!
//! The partner plays through the same `PlayerCmd` interface as a person, so it
//! obeys every rule of the game (snow costs, cooldowns, jumps). Every tick it:
//!
//! 1. **senses danger** — boss telegraphs, falling icicles, shockwaves, spike
//!    lines, vortexes, enemy wind-ups, musket balls, fire bombs and cannonballs —
//!    and dodges (step away, jump, slide, or sabre-deflect a bullet);
//! 2. **re-plans** a few times per second with a priority list: revive a downed
//!    partner, grab a heart when it needs it more than the person, refill snow,
//!    defend the castle (mice nearest the gate first, then whoever attacks the
//!    person), roll a snowball into a crowd, build forts in calm moments, guard;
//! 3. **executes** the plan with a standoff distance per enemy type, keeps its
//!    snowballs for the right moment and uses the sabre at close range;
//! 4. watches itself for **getting stuck** and backs off / jumps out of it.
//!
//! It reacts to the person's state: guards a wounded partner, prefers the mice
//! that are hitting them, leaves hearts to them when they are hurt worse,
//! avoids their snowdrift and leaves the shared ultimate to them unless things
//! get desperate.

use crate::bosses::mouse_king::KState;
use crate::enemies::{EState, EnemyKind, Target};
use crate::input::{Action, PlayerCmd};
use crate::player::{PState, REVIVE_RANGE};
use crate::projectiles::{ProjKind, Team};
use crate::waves::Stage;
use crate::world::{BuildKind, HazardKind, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    /// tutorial: stay near the person, do not spoil the lesson
    Follow,
    /// hold a defensive spot in front of the castle
    Guard,
    /// fight a mouse or the king
    Engage,
    /// refill snow at a drift
    Gather,
    /// put up a fort
    Build,
    /// push a growing snowball into a crowd
    Roll,
    /// pick up a heart / baursak
    Pickup,
    /// stand next to the downed partner to get them back up
    Revive,
}

pub const GOAL_COUNT: usize = 8;

impl Goal {
    fn idx(self) -> usize {
        self as usize
    }
}

/// Counters exposed for tests and debugging overlays.
#[derive(Clone, Debug, Default)]
pub struct AiStats {
    pub decisions: u32,
    pub goal_time: [f32; GOAL_COUNT],
    pub dodges: u32,
    pub jumps: u32,
    pub deflects: u32,
    pub builds: u32,
    pub rolls: u32,
    pub ults: u32,
    pub unsticks: u32,
    pub stuck_time: f32,
    pub shots_held: f32,
    pub slashes: u32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Dodge {
    dir: f32,
    jump: bool,
    slash: bool,
    slide: bool,
}

pub struct AiBrain {
    pub me: usize,
    last: PlayerCmd,
    pub goal: Goal,
    pub goal_x: f32,
    target: Option<u32>,
    target_boss: bool,
    think_t: f32,
    jump_hold: f32,
    jump_cd: f32,
    stuck_t: f32,
    last_x: f32,
    win_t: f32,
    want_t: f32,
    want_dir: f32,
    unstick_t: f32,
    unstick_dir: f32,
    roll_t: f32,
    build_kind: BuildKind,
    build_t: f32,
    bad_spots: Vec<(f32, f32)>,
    gather_drift: Option<f32>,
    pickup_x: f32,
    rng: u32,
    pub stats: AiStats,
}

impl AiBrain {
    pub fn new(me: usize) -> AiBrain {
        AiBrain {
            me,
            last: PlayerCmd::default(),
            goal: Goal::Guard,
            goal_x: 900.0,
            target: None,
            target_boss: false,
            think_t: 0.0,
            jump_hold: 0.0,
            jump_cd: 0.0,
            stuck_t: 0.0,
            last_x: 0.0,
            win_t: 0.0,
            want_t: 0.0,
            want_dir: 0.0,
            unstick_t: 0.0,
            unstick_dir: 0.0,
            roll_t: 0.0,
            build_kind: BuildKind::Tower,
            build_t: 0.0,
            bad_spots: Vec::new(),
            gather_drift: None,
            pickup_x: 0.0,
            rng: 0x9E37_79B9 ^ (me as u32 + 1).wrapping_mul(0x85EB_CA6B),
            stats: AiStats::default(),
        }
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng % 10_000) as f32 / 10_000.0
    }

    /// Produce this tick's command for hero `self.me`.
    pub fn think(&mut self, w: &World, dt: f32) -> PlayerCmd {
        let mut out = PlayerCmd::after(&self.last);
        let me = self.me;
        let Some(p) = w.players.get(me) else {
            return out;
        };
        self.jump_hold = (self.jump_hold - dt).max(0.0);
        self.jump_cd = (self.jump_cd - dt).max(0.0);
        self.unstick_t = (self.unstick_t - dt).max(0.0);
        for s in self.bad_spots.iter_mut() {
            s.1 -= dt;
        }
        self.bad_spots.retain(|s| s.1 > 0.0);
        if !p.alive() || w.outcome.is_some() || w.in_ult(me) {
            self.last = out;
            return out;
        }
        self.stats.goal_time[self.goal.idx()] += dt;

        // keep a jump held for full height while the timer runs
        if self.jump_hold > 0.0 {
            out.set(Action::Jump, true);
        }

        // ------------------------------------------------------ 1. planning
        self.think_t -= dt;
        if self.think_t <= 0.0 {
            self.decide(w);
            self.think_t = 0.1 + self.rand() * 0.1;
            self.stats.decisions += 1;
        }

        // ------------------------------------------------------ 2. execution
        let mut move_x = self.execute(w, &mut out, dt);

        // ------------------------------------------------------ 3. danger overrides
        if let Some(d) = self.sense_danger(w) {
            self.stats.dodges += 1;
            if d.dir != 0.0 {
                move_x = d.dir;
                // a dodge cancels gathering / pushing
                out.set(Action::Collect, false);
                if p.pushing.is_some() {
                    out.set(Action::Roll, false);
                }
            }
            if d.slash && p.slash_cd <= 0.0 {
                self.tap(&mut out, Action::Slash);
                self.stats.deflects += 1;
            }
            if d.jump {
                self.jump(&mut out);
            }
            if d.slide && p.slide_cd <= 0.0 && p.body.on_ground {
                self.tap(&mut out, Action::Slide);
            }
        }

        // ------------------------------------------------------ 4. unstick watchdog
        let px = p.body.pos.x;
        let wants_move = move_x.abs() > 0.4;
        let acting = p.collecting
            || p.pushing.is_some()
            || !matches!(p.state, PState::Normal | PState::Slide);
        // judge progress over half-second windows, so turning around or a
        // dodge does not count as being stuck
        self.win_t += dt;
        if wants_move && !acting {
            self.want_t += dt;
            self.want_dir += move_x.signum() * dt;
        }
        if self.win_t >= 0.5 {
            let moved = (px - self.last_x).abs();
            if self.want_t > 0.42 && self.want_dir.abs() > 0.35 && moved < 14.0 {
                self.stuck_t += self.win_t;
                self.stats.stuck_time += self.win_t;
            } else {
                self.stuck_t = 0.0;
            }
            self.win_t = 0.0;
            self.want_t = 0.0;
            self.want_dir = 0.0;
            self.last_x = px;
        }
        if self.stuck_t >= 0.5 && self.jump_cd <= 0.0 {
            self.jump(&mut out);
        }
        if self.stuck_t >= 1.0 {
            self.stuck_t = 0.0;
            self.unstick_t = 0.6;
            self.unstick_dir = -move_x.signum();
            self.think_t = 0.6;
            self.stats.unsticks += 1;
            // drop the plan that walked us into a wall
            if self.goal == Goal::Build {
                self.bad_spots.push((self.goal_x, 6.0));
            }
            self.goal = Goal::Guard;
        }
        if self.unstick_t > 0.0 {
            move_x = self.unstick_dir;
        }
        // never press against the edges of the arena
        let wmax = w.bal.world.width - 70.0;
        if (px < 75.0 && move_x < 0.0) || (px > wmax && move_x > 0.0) {
            move_x = 0.0;
            self.think_t = 0.0;
        }

        // drop through a platform when the goal is far below / beside it
        if p.body.platform.is_some() && (self.goal_x - px).abs() > 160.0 {
            out.move_y = 1.0;
            self.tap(&mut out, Action::Jump);
        }

        out.move_x = move_x.clamp(-1.0, 1.0);
        if out.down(Action::Shoot) {
            self.stats.shots_held += dt;
        }
        self.last = out;
        out
    }

    fn tap(&mut self, out: &mut PlayerCmd, a: Action) {
        // a press needs an edge: alternate ticks so it is never "held"
        if !self.last.down(a) {
            out.set(a, true);
            if a == Action::Slash {
                self.stats.slashes += 1;
            }
        }
    }

    fn jump(&mut self, out: &mut PlayerCmd) {
        if self.jump_cd > 0.0 || self.last.down(Action::Jump) {
            return;
        }
        out.set(Action::Jump, true);
        self.jump_hold = 0.28;
        self.jump_cd = 0.45;
        self.stats.jumps += 1;
    }

    // ================================================================ planning

    fn partner(&self, w: &World) -> Option<usize> {
        (0..w.players.len()).find(|&i| i != self.me)
    }

    fn decide(&mut self, w: &World) {
        let me = self.me;
        let p = &w.players[me];
        let px = p.body.pos.x;
        let bal = &w.bal;
        let castle = bal.world.castle_x;
        let partner = self.partner(w).map(|i| &w.players[i]);
        let max_snow = bal.player.max_snow;

        // keep a running roll / build until it resolves
        if self.goal == Goal::Roll && (self.roll_t > 0.0 || p.pushing.is_some()) {
            return;
        }

        // tutorial: tag along, the lesson belongs to the person
        if w.waves.stage == Stage::Tutorial {
            if let Some(q) = partner {
                self.goal = Goal::Follow;
                self.goal_x = q.body.pos.x - 170.0;
                return;
            }
        }

        let enemies: Vec<&crate::enemies::Enemy> = w
            .enemies
            .iter()
            .filter(|e| e.active() && !e.training)
            .collect();
        let boss = w.boss.as_ref().filter(|b| b.targetable());
        let nearest_threat = enemies
            .iter()
            .map(|e| (e.pos.x - px).abs())
            .fold(f32::MAX, f32::min)
            .min(boss.map(|b| (b.pos.x - px).abs()).unwrap_or(f32::MAX));
        let gate_threat = enemies.iter().any(|e| e.pos.x < castle + 320.0);

        // 1. revive a downed partner
        if let Some(q) = partner {
            if !q.alive() && w.outcome.is_none() {
                let danger_near_body = enemies
                    .iter()
                    .filter(|e| (e.pos.x - q.body.pos.x).abs() < 160.0)
                    .count();
                if danger_near_body <= 1 || p.hp >= 3 {
                    self.goal = Goal::Revive;
                    self.goal_x = q.body.pos.x + if q.body.pos.x > castle + 200.0 { -40.0 } else { 40.0 };
                    return;
                }
            }
        }

        // 2. hearts: take one only if the person needs it less
        if p.hp < bal.player.max_hp {
            let need_more = match partner {
                Some(q) if q.alive() && !q.ai => p.hp < q.hp || (p.hp <= 2 && q.hp <= 2),
                _ => true,
            };
            if need_more {
                if let Some(k) = w
                    .pickups
                    .iter()
                    .filter(|k| k.t > 0.3 && k.t < 13.0)
                    .filter(|k| k.pos.x > 90.0 && k.pos.x < bal.world.width - 90.0)
                    .min_by(|a, b| (a.pos.x - px).abs().total_cmp(&(b.pos.x - px).abs()))
                {
                    if (k.pos.x - px).abs() < 900.0 {
                        self.goal = Goal::Pickup;
                        self.pickup_x = k.pos.x;
                        self.goal_x = k.pos.x;
                        return;
                    }
                }
            }
        }

        // 3. snow: refill when empty, or top up when nothing is close
        let low = p.snow < bal.player.shot_cost * 4.0;
        let calm = nearest_threat > 520.0 && !gate_threat;
        let topping = self.goal == Goal::Gather && p.snow < max_snow * 0.85 && nearest_threat > 260.0 && !gate_threat;
        if (low && !(gate_threat && p.snow >= bal.player.shot_cost)) || topping || (calm && p.snow < max_snow * 0.45) {
            if let Some(dx) = self.pick_drift(w) {
                self.goal = Goal::Gather;
                self.gather_drift = Some(dx);
                self.goal_x = dx;
                return;
            }
        }

        // 4. a snowball into a crowd
        let ahead: Vec<f32> = enemies
            .iter()
            .map(|e| e.pos.x - px)
            .filter(|d| *d > 110.0 && *d < 700.0)
            .collect();
        if ahead.len() >= 3
            && p.snow >= bal.snow.roll_cost + 4.0
            && p.body.on_ground
            && p.body.platform.is_none()
            && p.state == PState::Normal
            && !enemies.iter().any(|e| (e.pos.x - px).abs() < 110.0)
        {
            self.goal = Goal::Roll;
            self.roll_t = 0.55 + self.rand() * 0.35;
            self.goal_x = px + 300.0;
            return;
        }

        // 5. forts in calm moments
        let calm_for_build = nearest_threat > 380.0 && !gate_threat;
        if calm_for_build && matches!(w.waves.stage, Stage::Wave(_) | Stage::Break(_) | Stage::Intro | Stage::Boss | Stage::BossIntro) {
            if let Some((kind, spot)) = self.pick_build(w) {
                if self.goal != Goal::Build || (self.goal_x - (spot - 115.0)).abs() > 5.0 {
                    self.build_t = 0.0;
                }
                self.goal = Goal::Build;
                self.build_kind = kind;
                self.goal_x = spot - 115.0;
                return;
            }
        }

        // 6. fight
        let partner_idx = self.partner(w);
        let partner_hurt = partner
            .map(|q| q.alive() && (q.since_hurt < 2.0 || q.hp <= 2))
            .unwrap_or(false);
        let mut best: Option<(f32, u32, f32)> = None;
        for e in &enemies {
            let mut score = 2400.0 - (e.pos.x - castle).max(0.0);
            if let (Target::Hero(t), Some(pi)) = (e.target, partner_idx) {
                if t == pi {
                    score += 700.0;
                }
            }
            if partner_hurt {
                if let Some(q) = partner {
                    if (e.pos.x - q.body.pos.x).abs() < 320.0 {
                        score += 500.0;
                    }
                }
            }
            if matches!(e.target, Target::Fort(_) | Target::Castle) {
                score += 250.0;
            }
            if e.kind.ranged() {
                score += 150.0;
            }
            if e.frozen > 0.0 {
                score -= 200.0;
            }
            score -= (e.pos.x - px).abs() * 0.55;
            if best.map(|b| score > b.0).unwrap_or(true) {
                best = Some((score, e.id, e.pos.x));
            }
        }
        if let Some(b) = boss {
            // summoned mice at the gate come first, then the king
            let score = 1500.0 - (b.pos.x - px).abs() * 0.4;
            if best.map(|x| score > x.0).unwrap_or(true) {
                self.goal = Goal::Engage;
                self.target = None;
                self.target_boss = true;
                self.goal_x = b.pos.x;
                return;
            }
        }
        if let Some((_, id, x)) = best {
            self.goal = Goal::Engage;
            self.target = Some(id);
            self.target_boss = false;
            self.goal_x = x;
            return;
        }

        // 7. guard: in front of the castle, beside (not inside) the partner,
        //    or in front of a wounded partner as a bodyguard
        let mut guard = castle + 430.0;
        if let Some(q) = partner {
            if q.alive() {
                if q.hp <= 2 {
                    guard = q.body.pos.x + 150.0;
                } else if (q.body.pos.x - guard).abs() < 160.0 {
                    guard = q.body.pos.x + 210.0;
                }
            }
        }
        self.goal = Goal::Guard;
        self.target = None;
        self.target_boss = false;
        self.goal_x = guard.clamp(castle + 120.0, w.bal.world.width - 200.0);
    }

    /// Best drift to gather from: plenty of snow, near, toward the castle when
    /// mice are close, and not the one the partner is digging in.
    fn pick_drift(&self, w: &World) -> Option<f32> {
        let p = &w.players[self.me];
        let px = p.body.pos.x;
        let partner_drift = self
            .partner(w)
            .map(|i| &w.players[i])
            .filter(|q| q.collecting)
            .map(|q| q.body.pos.x);
        let front = w
            .enemies
            .iter()
            .filter(|e| e.active())
            .map(|e| e.pos.x)
            .fold(f32::MAX, f32::min);
        w.drifts
            .iter()
            .filter(|d| d.amount > 5.0)
            .filter(|d| partner_drift.map(|x| (x - d.x).abs() > 140.0).unwrap_or(true))
            .filter(|d| d.x < front - 160.0 || front == f32::MAX)
            .map(|d| {
                let cost = (d.x - px).abs() - d.amount * 6.0;
                (cost, d.x)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|c| c.1)
    }

    /// A fort worth building and where: towers just ahead of the castle, walls
    /// further out, a snowman when forts already stand.
    fn pick_build(&self, w: &World) -> Option<(BuildKind, f32)> {
        let p = &w.players[self.me];
        let castle = w.bal.world.castle_x;
        let alive: Vec<&crate::building::Structure> =
            w.structures.iter().filter(|s| s.alive).collect();
        if alive.len() >= 5 {
            return None;
        }
        let towers = alive.iter().filter(|s| s.kind == BuildKind::Tower).count();
        let walls = alive.iter().filter(|s| s.kind == BuildKind::Wall).count();
        let kind = if towers < 2 {
            BuildKind::Tower
        } else if walls < 2 {
            BuildKind::Wall
        } else {
            BuildKind::Snowman
        };
        let cost = w.build_cost(kind);
        if p.snow < cost + 8.0 {
            return None;
        }
        let (lo, hi) = match kind {
            BuildKind::Tower => (castle + 260.0, castle + 620.0),
            BuildKind::Wall => (castle + 600.0, castle + 1000.0),
            BuildKind::Snowman => (castle + 380.0, castle + 800.0),
        };
        let half = match kind {
            BuildKind::Wall => 60.0,
            BuildKind::Tower => 50.0,
            BuildKind::Snowman => 40.0,
        };
        let mut x = lo;
        while x <= hi {
            let free = alive
                .iter()
                .all(|s| (s.x - x).abs() >= half + s.width() * 0.5 + 10.0)
                && x >= w.bal.world.build_min_x
                && x <= w.bal.world.build_max_x
                && self.bad_spots.iter().all(|b| (b.0 - (x - 115.0)).abs() > 30.0)
                && !w.drifts.iter().any(|d| (d.x - x).abs() < 40.0 && d.amount > 20.0)
                && !w.ice.iter().any(|z| x > z.x0 - 30.0 && x < z.x1 + 30.0);
            if free {
                return Some((kind, (x / 10.0).round() * 10.0));
            }
            x += 60.0;
        }
        None
    }

    // ================================================================ execution

    /// Returns the wanted horizontal stick value and fills action buttons.
    fn execute(&mut self, w: &World, out: &mut PlayerCmd, dt: f32) -> f32 {
        let me = self.me;
        let p = &w.players[me];
        let px = p.body.pos.x;
        let bal = &w.bal;
        let mut move_x = 0.0;
        let mut aim: Option<f32> = None;
        let mut allow_shoot = true;

        match self.goal {
            Goal::Follow => {
                if let Some(q) = self.partner(w).map(|i| &w.players[i]) {
                    self.goal_x = q.body.pos.x - 170.0 * q.facing.max(0.3);
                }
                move_x = steer(px, self.goal_x, 50.0);
                allow_shoot = false;
            }
            Goal::Guard => {
                move_x = steer(px, self.goal_x, 40.0);
                if move_x == 0.0 {
                    aim = Some(px + 400.0);
                }
            }
            Goal::Pickup => {
                let still = w.pickups.iter().any(|k| (k.pos.x - self.pickup_x).abs() < 40.0);
                if !still {
                    self.think_t = 0.0;
                }
                move_x = steer(px, self.pickup_x, 10.0);
            }
            Goal::Revive => {
                if let Some(q) = self.partner(w).map(|i| &w.players[i]) {
                    if q.alive() {
                        self.think_t = 0.0;
                    } else {
                        let tx = q.body.pos.x;
                        let d = (tx - px).abs();
                        if d > REVIVE_RANGE * 0.55 {
                            move_x = steer(px, tx, 6.0);
                        }
                    }
                }
            }
            Goal::Gather => {
                let dx = self.gather_drift.unwrap_or(self.goal_x);
                let drift = w
                    .drifts
                    .iter()
                    .filter(|d| (d.x - dx).abs() < 30.0)
                    .min_by(|a, b| (a.x - dx).abs().total_cmp(&(b.x - dx).abs()));
                match drift {
                    Some(d) if d.amount > 0.6 => {
                        let reach = bal.player.collect_range + d.radius() - 25.0;
                        if (d.x - px).abs() > reach {
                            move_x = steer(px, d.x, 8.0);
                        } else if p.snow < bal.player.max_snow - 0.5 {
                            out.set(Action::Collect, true);
                            allow_shoot = false;
                        } else {
                            self.think_t = 0.0;
                        }
                    }
                    _ => self.think_t = 0.0,
                }
            }
            Goal::Build => {
                self.build_t += dt;
                move_x = steer(px, self.goal_x, 10.0);
                allow_shoot = false;
                if move_x == 0.0 && p.body.on_ground && p.body.vel.x.abs() < 40.0 {
                    if p.facing < 0.0 {
                        move_x = 0.15;
                    } else if p.selected != self.build_kind {
                        let a = match self.build_kind {
                            BuildKind::Wall => Action::Select1,
                            BuildKind::Tower => Action::Select2,
                            BuildKind::Snowman => Action::Select3,
                        };
                        self.tap(out, a);
                    } else {
                        let x = w.build_target_x(me);
                        if w.can_build_at(me, self.build_kind, x) && p.snow >= w.build_cost(self.build_kind) {
                            self.tap(out, Action::Build);
                            if out.down(Action::Build) {
                                self.stats.builds += 1;
                                self.think_t = 0.35;
                                self.goal = Goal::Guard;
                            }
                        } else {
                            self.bad_spots.push((self.goal_x, 8.0));
                            self.think_t = 0.0;
                        }
                    }
                }
                if self.build_t > 4.0 {
                    self.bad_spots.push((self.goal_x, 8.0));
                    self.think_t = 0.0;
                }
            }
            Goal::Roll => {
                allow_shoot = false;
                if p.pushing.is_none() && self.roll_t > 0.0 {
                    if p.snow >= bal.snow.roll_cost && p.body.on_ground && p.state == PState::Normal {
                        if p.facing < 0.0 {
                            move_x = 1.0;
                        } else {
                            self.tap(out, Action::Roll);
                            if out.down(Action::Roll) {
                                self.stats.rolls += 1;
                            }
                        }
                    } else {
                        self.roll_t = 0.0;
                    }
                }
                if p.pushing.is_some() {
                    self.roll_t -= dt;
                    if self.roll_t > 0.0 {
                        out.set(Action::Roll, true);
                        move_x = 1.0;
                    } else {
                        // let go: the ball launches on release
                        self.think_t = 0.15;
                        self.goal = Goal::Guard;
                    }
                } else if self.roll_t <= 0.0 {
                    self.think_t = 0.0;
                    self.goal = Goal::Guard;
                }
            }
            Goal::Engage => {
                let (tx, kind, ranged_enemy) = if self.target_boss {
                    match w.boss.as_ref().filter(|b| b.targetable()) {
                        Some(b) => (b.pos.x, None, false),
                        None => {
                            self.think_t = 0.0;
                            (self.goal_x, None, false)
                        }
                    }
                } else {
                    match self
                        .target
                        .and_then(|id| w.enemies.iter().find(|e| e.id == id && e.active()))
                    {
                        Some(e) => (e.pos.x, Some(e.kind), e.kind.ranged()),
                        None => {
                            self.think_t = 0.0;
                            (self.goal_x, None, false)
                        }
                    }
                };
                self.goal_x = tx;
                let has_snow = p.snow >= bal.player.shot_cost;
                let hurt = p.hp <= 2;
                let mut standoff = if self.target_boss {
                    let reach = w.boss.as_ref().map(|b| 330.0 * b.scale).unwrap_or(330.0);
                    reach + 120.0
                } else if ranged_enemy {
                    if kind == Some(EnemyKind::Cannoneer) { 150.0 } else { 230.0 }
                } else {
                    280.0
                };
                if hurt {
                    standoff += 110.0;
                }
                if !has_snow {
                    standoff = if self.target_boss { standoff } else { 70.0 };
                }
                // stand between the castle and the mouse when possible
                let side = if tx >= px - 30.0 { -1.0 } else { 1.0 };
                let want = (tx + side * standoff)
                    .clamp(bal.world.castle_x + 40.0, bal.world.width - 80.0);
                move_x = steer(px, want, 24.0);
                aim = Some(tx);
            }
        }

        // ---- face and fire at the aim point, or anything in the line of fire
        let shoot_target = aim.or_else(|| self.line_target(w));
        if let Some(tx) = shoot_target {
            let dir = (tx - px).signum();
            let dist = (tx - px).abs();
            if allow_shoot && p.snow >= bal.player.shot_cost && dist < 820.0 && p.state == PState::Normal {
                if p.facing != dir && move_x == 0.0 {
                    move_x = dir * 0.12;
                }
                if p.facing == dir && !p.collecting && p.pushing.is_none() {
                    // keep a little snow for a fort while guarding in calm moments
                    let reserve = if self.goal == Goal::Guard && dist > 600.0 { 10.0 } else { 0.0 };
                    if p.snow > reserve + bal.player.shot_cost {
                        out.set(Action::Shoot, true);
                    }
                }
            }
        }

        // ---- sabre at close range (also without snow)
        if p.slash_cd <= 0.0 && matches!(p.state, PState::Normal | PState::Slide) && p.pushing.is_none() {
            let reach = bal.player.slash_range * 0.9;
            let close = w
                .enemies
                .iter()
                .filter(|e| e.active() && !(e.training && self.goal == Goal::Follow))
                .map(|e| e.pos.x - px)
                .filter(|d| d.abs() < reach && (p.body.pos.y - w.ground()).abs() < 120.0)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()));
            let boss_close = w
                .boss
                .as_ref()
                .filter(|b| b.targetable())
                .map(|b| b.pos.x - px)
                .filter(|d| d.abs() < 160.0);
            if let Some(d) = close.or(boss_close) {
                if d.signum() == p.facing || d.abs() < 24.0 {
                    out.set(Action::Collect, false);
                    self.tap(out, Action::Slash);
                } else {
                    move_x = d.signum() * 0.2;
                }
            }
        }

        // ---- ultimate
        self.maybe_ult(w, out);
        move_x
    }

    /// Nearest enemy on the ground in front of or behind us within range.
    fn line_target(&self, w: &World) -> Option<f32> {
        let p = &w.players[self.me];
        let px = p.body.pos.x;
        let g = w.ground();
        if (p.body.pos.y - g).abs() > 140.0 {
            return None;
        }
        w.enemies
            .iter()
            .filter(|e| e.active() && !e.training)
            .map(|e| e.pos.x)
            .filter(|x| (x - px).abs() < 700.0)
            .min_by(|a, b| (a - px).abs().total_cmp(&(b - px).abs()))
    }

    fn maybe_ult(&mut self, w: &World, out: &mut PlayerCmd) {
        if !w.ult.ready() || w.outcome.is_some() {
            return;
        }
        let me = self.me;
        let p = &w.players[me];
        if p.state != PState::Normal {
            return;
        }
        let left = w.cam.left();
        let right = w.cam.right();
        let on_screen = w
            .enemies
            .iter()
            .filter(|e| e.active() && !e.training && e.pos.x > left && e.pos.x < right)
            .count();
        let near_me = w
            .enemies
            .iter()
            .filter(|e| e.active() && (e.pos.x - p.body.pos.x).abs() < 320.0)
            .count();
        let boss_hard = w
            .boss
            .as_ref()
            .map(|b| b.targetable() && b.phase >= 2)
            .unwrap_or(false);
        let partner = self.partner(w).map(|i| &w.players[i]);
        let partner_down = partner.map(|q| !q.alive()).unwrap_or(false);
        let castle_low = w.castle_hp < w.bal.castle.max_hp * 0.3;
        let emergency = castle_low
            || boss_hard
            || on_screen >= 6
            || (partner_down && on_screen >= 3)
            || (p.hp <= 1 && near_me >= 2);
        let human_partner = partner.map(|q| q.alive() && !q.ai).unwrap_or(false);
        let go = if human_partner {
            // the gauge is shared: leave it to the person unless they wait too long
            (emergency && w.ult.ready_t > 1.5) || (on_screen >= 4 && w.ult.ready_t > 7.0)
        } else {
            emergency || on_screen >= 4
        };
        if go {
            self.tap(out, Action::Ult);
            if out.down(Action::Ult) {
                self.stats.ults += 1;
            }
        }
    }

    // ================================================================ danger

    fn sense_danger(&mut self, w: &World) -> Option<Dodge> {
        let p = &w.players[self.me];
        let px = p.body.pos.x;
        let py = p.body.pos.y;
        let g = w.ground();
        let castle = w.bal.world.castle_x;
        // prefer escaping toward open ground on the castle side when equal
        let away = |from: f32| -> f32 {
            let d = px - from;
            if d.abs() < 4.0 {
                if px - castle > 300.0 {
                    -1.0
                } else {
                    1.0
                }
            } else {
                d.signum()
            }
        };
        let mut dodge: Option<Dodge> = None;
        let set = |d: Dodge, dodge: &mut Option<Dodge>| {
            let cur = dodge.get_or_insert(Dodge::default());
            if d.dir != 0.0 {
                cur.dir = d.dir;
            }
            cur.jump |= d.jump;
            cur.slash |= d.slash;
            cur.slide |= d.slide;
        };

        for h in &w.hazards {
            let live = h.t > h.warn;
            match h.kind {
                HazardKind::Icicle => {
                    if !h.hit && h.t < h.warn + 0.6 && (px - h.pos.x).abs() < 80.0 {
                        set(Dodge { dir: away(h.pos.x), ..Default::default() }, &mut dodge);
                    }
                }
                HazardKind::LandingMark => {
                    if (px - h.pos.x).abs() < 200.0 {
                        set(Dodge { dir: away(h.pos.x), ..Default::default() }, &mut dodge);
                    }
                }
                HazardKind::Shockwave | HazardKind::SpikeLine => {
                    let bit = 1u8 << self.me;
                    if live && h.mask & bit == 0 {
                        let rel = px - h.pos.x;
                        let coming = rel * h.dir > -20.0;
                        let reach = 40.0 + h.speed.max(200.0) * 0.16;
                        if coming && rel.abs() < reach && p.body.on_ground {
                            set(Dodge { jump: true, ..Default::default() }, &mut dodge);
                        }
                    } else if !live && h.kind == HazardKind::SpikeLine {
                        let rel = (px - h.pos.x) * h.dir;
                        if rel > -30.0 && rel < 120.0 {
                            set(Dodge { dir: -h.dir, ..Default::default() }, &mut dodge);
                        }
                    }
                }
                HazardKind::Vortex => {
                    if (h.pos.x - px).abs() < 250.0 {
                        set(Dodge { dir: away(h.pos.x), jump: (h.pos.x - px).abs() < 90.0, ..Default::default() }, &mut dodge);
                    }
                }
            }
        }

        if let Some(b) = w.boss.as_ref() {
            let d = px - b.pos.x;
            let reach = 330.0 * b.scale + 70.0;
            if b.state == KState::SlashWindup && d * b.facing > -40.0 && d.abs() < reach {
                set(Dodge { dir: d.signum(), slide: d.abs() < reach * 0.6, ..Default::default() }, &mut dodge);
            }
            if matches!(b.state, KState::Walk | KState::Idle | KState::Taunt) && d.abs() < 120.0 && b.targetable() {
                set(Dodge { dir: away(b.pos.x), ..Default::default() }, &mut dodge);
            }
        }

        for e in w.enemies.iter().filter(|e| e.active()) {
            if e.state == EState::Windup && e.target == Target::Hero(self.me) && !e.kind.ranged() {
                let d = px - e.pos.x;
                if d.abs() < e.cfg.range + 60.0 && e.state_t > e.kind.windup() * 0.35 {
                    set(Dodge { dir: away(e.pos.x), jump: e.kind == EnemyKind::Heavy || p.hp <= 2, ..Default::default() }, &mut dodge);
                }
            }
        }

        for q in w.projectiles.iter().filter(|q| q.alive && q.team == Team::Enemy) {
            match q.kind {
                ProjKind::Bullet | ProjKind::BossIce => {
                    let rel = px - q.pos.x;
                    if q.vel.x * rel <= 0.0 || q.vel.x.abs() < 1.0 {
                        continue;
                    }
                    let t = rel.abs() / q.vel.x.abs();
                    let y = q.pos.y + q.vel.y * t;
                    if t < 0.4 && y > py - 140.0 && y < py + 10.0 {
                        let facing_it = (q.pos.x - px).signum() == p.facing;
                        if rel.abs() < 115.0 && facing_it && p.slash_cd <= 0.0 && q.kind == ProjKind::Bullet {
                            set(Dodge { slash: true, ..Default::default() }, &mut dodge);
                        } else if t < 0.3 {
                            set(Dodge { jump: true, ..Default::default() }, &mut dodge);
                        }
                    }
                }
                ProjKind::FireBomb | ProjKind::Cannonball | ProjKind::BossFire => {
                    // predict where the arc meets the ground
                    let (mut x, mut y, mut vy) = (q.pos.x, q.pos.y, q.vel.y);
                    let mut t = 0.0;
                    while y < g - 2.0 && t < 2.0 {
                        let step = 1.0 / 30.0;
                        vy += q.gravity * step;
                        y += vy * step;
                        x += q.vel.x * step;
                        t += step;
                    }
                    let splash = if q.kind == ProjKind::Cannonball { 95.0 } else { 80.0 };
                    if t < 1.1 && (x - px).abs() < splash {
                        set(Dodge { dir: away(x), ..Default::default() }, &mut dodge);
                    }
                }
                _ => {}
            }
        }
        let _ = g;
        dodge
    }
}

/// Stick value that walks from `x` to `target`, easing in over the last pixels.
fn steer(x: f32, target: f32, dead: f32) -> f32 {
    let d = target - x;
    if d.abs() <= dead {
        0.0
    } else {
        (d / 70.0).clamp(-1.0, 1.0)
    }
}
