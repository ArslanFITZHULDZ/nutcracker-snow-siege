//! Balance configuration loaded from `config/balance.json`.
//! Every gameplay number that a designer may want to tune lives here.

use nanoserde::DeJson;
use std::collections::HashMap;
use crate::settings::Difficulty;

#[derive(DeJson, Clone, Debug)]
pub struct WorldCfg {
    pub width: f32,
    pub ground_y: f32,
    pub gravity: f32,
    pub castle_x: f32,
    pub build_min_x: f32,
    pub build_max_x: f32,
    pub spawn_x: f32,
}

#[derive(DeJson, Clone, Debug)]
pub struct PlayerCfg {
    pub max_hp: i32,
    pub run_speed: f32,
    pub accel: f32,
    pub decel: f32,
    pub air_accel: f32,
    pub ice_accel: f32,
    pub ice_decel: f32,
    pub jump_speed: f32,
    pub jump_cut: f32,
    pub coyote_time: f32,
    pub jump_buffer: f32,
    pub slide_speed: f32,
    pub slide_time: f32,
    pub slide_ice_bonus: f32,
    pub slide_cooldown: f32,
    pub shot_cooldown: f32,
    pub shot_speed: f32,
    pub shot_damage: f32,
    pub shot_cost: f32,
    pub slash_cooldown: f32,
    pub slash_damage: f32,
    pub slash_range: f32,
    pub invuln_time: f32,
    pub max_snow: f32,
    pub start_snow: f32,
    pub collect_rate: f32,
    #[nserde(default)]
    pub passive_snow_rate: f32,
    pub collect_range: f32,
    pub recoil: f32,
}

#[derive(DeJson, Clone, Debug)]
pub struct SnowCfg {
    pub drift_max: f32,
    pub drift_regen: f32,
    pub drift_regen_storm: f32,
    pub roll_cost: f32,
    pub roll_start_radius: f32,
    pub roll_max_radius: f32,
    pub roll_growth: f32,
    pub roll_launch_speed: f32,
    pub roll_friction: f32,
    pub roll_damage_per_radius: f32,
    pub puddle_refreeze: f32,
    pub melt_multiplier: f32,
}

#[derive(DeJson, Clone, Debug)]
pub struct StructureCfg {
    pub cost: f32,
    pub hp: f32,
    pub width: f32,
    #[nserde(default)]
    pub range: f32,
    #[nserde(default)]
    pub rate: f32,
    #[nserde(default)]
    pub damage: f32,
}

#[derive(DeJson, Clone, Debug)]
pub struct BuildCfg {
    pub wall: StructureCfg,
    pub tower: StructureCfg,
    pub snowman: StructureCfg,
}

#[derive(DeJson, Clone, Debug)]
pub struct CastleCfg {
    pub max_hp: f32,
}

#[derive(DeJson, Clone, Debug)]
pub struct UltimateCfg {
    pub charge_per_snow: f32,
    pub charge_per_hit: f32,
    pub charge_per_kill: f32,
    pub duration: f32,
    pub freeze_time: f32,
    pub boss_freeze_time: f32,
    pub ball_damage: f32,
    pub finale_damage: f32,
    pub boss_damage_scale: f32,
    pub repair_fraction: f32,
}

#[derive(DeJson, Clone, Debug)]
pub struct EnemyCfg {
    pub hp: f32,
    pub speed: f32,
    pub damage: f32,
    pub attack_rate: f32,
    pub range: f32,
    pub scale: f32,
    pub score: u32,
}

#[derive(DeJson, Clone, Debug)]
pub struct BossCfg {
    pub hp: f32,
    pub phase2_at: f32,
    pub phase3_at: f32,
    pub contact_damage: i32,
    pub slash_damage: i32,
    pub move_speed: f32,
    pub scale: f32,
}

#[derive(DeJson, Clone, Debug)]
pub struct Balance {
    pub world: WorldCfg,
    pub player: PlayerCfg,
    pub snow: SnowCfg,
    pub build: BuildCfg,
    pub castle: CastleCfg,
    pub ultimate: UltimateCfg,
    pub enemies: HashMap<String, EnemyCfg>,
    pub boss: BossCfg,
}

impl Balance {
    pub fn parse(src: &str) -> Result<Balance, String> {
        Balance::deserialize_json(src).map_err(|e| format!("balance.json: {e}"))
    }

    pub fn enemy(&self, name: &str) -> &EnemyCfg {
        self.enemies
            .get(name)
            .unwrap_or_else(|| self.enemies.get("runner").expect("runner enemy config"))
    }

    /// Apply a preset to a fresh copy of the balance before spawning the world.
    pub fn for_difficulty(mut self, difficulty: Difficulty) -> Balance {
        match difficulty {
            Difficulty::Cozy => {
                self.player.max_hp += 2;
                self.player.start_snow = (self.player.start_snow + 16.0).min(self.player.max_snow);
                self.player.collect_rate *= 1.35;
                self.player.passive_snow_rate = 1.25;
                self.player.shot_damage *= 1.35;
                self.player.invuln_time *= 1.25;
                self.castle.max_hp *= 1.25;
                self.boss.hp *= 0.7;
                self.boss.move_speed *= 0.85;
                for enemy in self.enemies.values_mut() {
                    enemy.hp *= 0.8;
                    enemy.damage *= 0.75;
                }
            }
            Difficulty::Classic => {}
            Difficulty::Challenge => {
                self.player.max_hp = (self.player.max_hp - 1).max(1);
                self.player.start_snow *= 0.75;
                self.boss.hp *= 1.15;
                self.castle.max_hp *= 0.85;
                for enemy in self.enemies.values_mut() {
                    enemy.hp *= 1.15;
                    enemy.damage *= 1.15;
                }
            }
        }
        self
    }
}

/// The shipped config, embedded so the game can never start without balance data.
pub const DEFAULT_BALANCE: &str = include_str!("../config/balance.json");
