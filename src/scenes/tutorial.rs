//! Interactive tutorial: one mechanic at a time, taught in the arena itself.

use crate::input::Action;
use crate::waves::Stage;
use crate::world::World;

/// (prompt key, placeholder → action) for each step.
pub const STEPS: &[(&str, &[(&str, Action)])] = &[
    ("tut_move", &[("MOVE", Action::Right)]),
    ("tut_jump", &[("JUMP", Action::Jump)]),
    ("tut_collect", &[("COLLECT", Action::Collect)]),
    ("tut_shoot", &[("SHOOT", Action::Shoot)]),
    (
        "tut_build",
        &[("BUILD", Action::Build), ("SELECT", Action::SelectNext)],
    ),
    ("tut_slide", &[("SLIDE", Action::Slide)]),
    ("tut_roll", &[("ROLL", Action::Roll)]),
];

impl World {
    pub fn tutorial_prompt(&self) -> Option<(&'static str, &'static [(&'static str, Action)])> {
        if self.waves.stage != Stage::Tutorial {
            return None;
        }
        STEPS
            .get(self.waves.tutorial_step as usize)
            .map(|s| (s.0, s.1))
    }

    /// Where the tutorial wants the hero to go (for the hint arrow).
    pub fn tutorial_marker(&self) -> Option<f32> {
        if self.waves.stage != Stage::Tutorial {
            return None;
        }
        match self.waves.tutorial_step {
            2 => self
                .drifts
                .iter()
                .filter(|d| d.amount > 3.0)
                .min_by(|a, b| {
                    (a.x - self.players[0].body.pos.x)
                        .abs()
                        .partial_cmp(&(b.x - self.players[0].body.pos.x).abs())
                        .unwrap()
                })
                .map(|d| d.x),
            5 => self.ice.first().map(|z| (z.x0 + z.x1) * 0.5),
            _ => None,
        }
    }

    pub fn update_tutorial(&mut self, dt: f32) {
        self.waves.tutorial_t += dt;
        let p = &self.players[0];
        let done = match self.waves.tutorial_step {
            0 => p.moved > 260.0,
            1 => p.jumps >= 1,
            2 => p.collected >= 10.0,
            3 => p.thrown >= 3 && self.enemies.iter().all(|e| !e.training || !e.active()),
            4 => p.built >= 1,
            5 => p.slides_on_ice >= 1,
            6 => p.launched >= 1,
            _ => true,
        };
        if done && self.waves.tutorial_t > 0.6 {
            self.waves.tutorial_step += 1;
            self.waves.tutorial_t = 0.0;
            self.sound("collect", 0.8);
            self.enter_tutorial_step();
        }
    }

    fn enter_tutorial_step(&mut self) {
        let step = self.waves.tutorial_step;
        match step {
            3 => {
                let x = (self.players[0].body.pos.x + 620.0).min(self.bal.world.width - 100.0);
                for k in 0..2 {
                    let id =
                        self.spawn_enemy(crate::enemies::EnemyKind::Runner, x + k as f32 * 140.0);
                    if let Some(e) = self.enemies.iter_mut().find(|e| e.id == id) {
                        e.training = true;
                        e.hp = 2.0;
                    }
                }
                self.players[0].snow = self.players[0].snow.max(8.0);
            }
            4 => {
                let need = self.bal.build.wall.cost + 4.0;
                self.players[0].snow = self.players[0].snow.max(need);
                self.players[0].selected = crate::world::BuildKind::Wall;
            }
            6 => {
                self.players[0].snow = self.players[0].snow.max(self.bal.snow.roll_cost + 6.0);
            }
            n if n as usize >= STEPS.len() => self.finish_tutorial(),
            _ => {}
        }
    }

    pub fn finish_tutorial(&mut self) {
        if self.waves.stage != Stage::Tutorial {
            return;
        }
        for e in self.enemies.iter_mut().filter(|e| e.training) {
            e.alive = false;
        }
        self.tutorial_active = false;
        self.waves.stage = Stage::Intro;
        self.waves.t = 0.0;
        self.banner("tut_done", "", 2.0, false);
        self.players[0].snow = self.players[0].snow.max(self.bal.player.start_snow);
    }
}
