//! Headless simulation tests for the three game modes, the computer partner
//! and co-op rules. The simulation does not touch the GPU, so whole games can
//! be played here in a fraction of a second.

use std::rc::Rc;

use macroquad::prelude::vec2;
use snow_siege::ai::Goal;
use snow_siege::animation::ClipLibrary;
use snow_siege::config::{Balance, DEFAULT_BALANCE};
use snow_siege::input::{Action, PlayerCmd};
use snow_siege::settings::Difficulty;
use snow_siege::waves::Stage;
use snow_siege::physics::FIXED_DT;
use snow_siege::world::{HeroSetup, Outcome, World};

fn world(heroes: &[HeroSetup], tutorial: bool, seed: u64, diff: Difficulty) -> World {
    macroquad::rand::srand(seed);
    let bal = Balance::parse(DEFAULT_BALANCE).unwrap().for_difficulty(diff);
    World::new(bal, Rc::new(ClipLibrary::load_default()), 400, 1.0, tutorial, heroes)
}

fn human(character: u8) -> HeroSetup {
    HeroSetup { character, ai: false }
}
fn ai(character: u8) -> HeroSetup {
    HeroSetup { character, ai: true }
}

/// Run until an outcome or `max` seconds; `cmd` drives the people.
fn run(w: &mut World, max: f32, mut cmd: impl FnMut(&World, usize) -> PlayerCmd) -> f32 {
    let mut t = 0.0;
    while t < max && w.outcome.is_none() {
        let cmds: Vec<PlayerCmd> = (0..2).map(|i| cmd(w, i)).collect();
        w.step(&cmds, FIXED_DT);
        t += FIXED_DT;
    }
    t
}

fn idle(_: &World, _: usize) -> PlayerCmd {
    PlayerCmd::default()
}

#[test]
fn every_mode_starts_and_runs() {
    let setups: [&[HeroSetup]; 3] = [&[human(0)], &[human(0), ai(2)], &[human(1), human(3)]];
    for (m, heroes) in setups.iter().enumerate() {
        for tutorial in [true, false] {
            let mut w = world(heroes, tutorial, 7 + m as u64, Difficulty::Classic);
            assert_eq!(w.players.len(), heroes.len());
            // people hold "right" and shoot, so systems get exercised
            run(&mut w, 40.0, |_, _| {
                let mut c = PlayerCmd::default();
                c.move_x = 0.6;
                c.set(Action::Shoot, true);
                c
            });
            for p in &w.players {
                assert!(p.body.pos.x.is_finite() && p.body.pos.y.is_finite());
                assert!(p.body.pos.x > 0.0 && p.body.pos.x < w.bal.world.width + 1.0);
            }
        }
    }
}

#[test]
fn duo_players_are_driven_independently() {
    let mut w = world(&[human(0), human(2)], false, 3, Difficulty::Classic);
    let x0 = [w.players[0].body.pos.x, w.players[1].body.pos.x];
    run(&mut w, 1.0, |_, i| {
        let mut c = PlayerCmd::default();
        c.move_x = if i == 0 { 1.0 } else { -1.0 };
        c
    });
    assert!(w.players[0].body.pos.x > x0[0] + 200.0, "P1 should walk right");
    assert!(w.players[1].body.pos.x < x0[1] - 100.0, "P2 should walk left");
    // P2 holds jump for a moment, P1 does nothing
    run(&mut w, 0.15, |_, i| {
        let mut c = PlayerCmd::default();
        c.set(Action::Jump, i == 1);
        c
    });
    let jumped = w.players[1].body.pos.y < w.ground() - 40.0;
    assert!(jumped, "P2 should be in the air");
    assert!(w.players[0].body.on_ground, "P1 should not have jumped");
}

/// The AI partner alone (the person stands still by the castle) must actually
/// defend: kill mice, gather snow, build, and do far better than nobody.
#[test]
fn ai_partner_defends_on_its_own() {
    let mut results = Vec::new();
    for seed in 1..=4u64 {
        // baseline: one idle person
        let mut solo = world(&[human(0)], false, seed, Difficulty::Classic);
        let solo_t = run(&mut solo, 600.0, idle);
        // the same with a computer partner
        let mut w = world(&[human(0), ai(2)], false, seed, Difficulty::Classic);
        let t = run(&mut w, 600.0, idle);
        let brain = w.brains[1].as_ref().unwrap();
        let st = brain.stats.clone();
        println!(
            "seed {seed}: solo-idle {:?} at {:.0}s kills {} | with AI {:?} at {:.0}s kills {} castle {:.0} builds {} rolls {} ults {} dodges {} jumps {} unsticks {} stuck {:.1}s goals {:?}",
            solo.outcome, solo_t, solo.stats.kills, w.outcome, t, w.stats.kills, w.castle_hp,
            st.builds, st.rolls, st.ults, st.dodges, st.jumps, st.unsticks, st.stuck_time, st.goal_time
        );
        assert!(w.stats.kills >= solo.stats.kills + 20, "AI should kill many mice");
        assert!(t > solo_t + 30.0 || w.outcome == Some(Outcome::Victory), "AI should hold out much longer");
        assert!(st.goal_time[Goal::Gather as usize] > 3.0, "AI should gather snow");
        assert!(st.goal_time[Goal::Engage as usize] > 20.0, "AI should fight");
        assert!(st.stuck_time < t * 0.05, "AI should rarely be stuck ({:.1}s)", st.stuck_time);
        results.push((w.outcome, t));
    }
    let wins = results.iter().filter(|r| r.0 == Some(Outcome::Victory)).count();
    println!("AI alone won {wins}/4 on Classic");
}

/// Two computer heroes should be able to finish the whole game, boss included.
#[test]
fn two_ai_heroes_can_win() {
    let mut wins = 0;
    for seed in 11..=16u64 {
        let mut w = world(&[ai(0), ai(1)], false, seed, Difficulty::Cozy);
        let t = run(&mut w, 900.0, idle);
        assert!(w.outcome.is_some(), "game stalled: seed {seed} stage {:?}", w.waves.stage);
        println!("seed {seed}: {:?} in {:.0}s kills {} castle {:.0} stage {:?}", w.outcome, t, w.stats.kills, w.castle_hp, w.waves.stage);
        if w.outcome == Some(Outcome::Victory) {
            wins += 1;
        }
    }
    assert!(wins >= 5, "two AI heroes won only {wins}/6 on Cozy");
}

/// The partner must not copy the person: the person walks back and forth on
/// the left, the partner keeps doing its own job.
#[test]
fn ai_does_not_mirror_the_player() {
    let mut w = world(&[human(0), ai(2)], false, 5, Difficulty::Classic);
    let mut same_dir = 0;
    let mut samples = 0;
    let mut t = 0.0f32;
    while t < 90.0 && w.outcome.is_none() {
        let dir = if (t / 2.0) as i32 % 2 == 0 { 1.0 } else { -1.0 };
        let mut c = PlayerCmd::default();
        c.move_x = dir;
        w.step(&[c, PlayerCmd::default()], FIXED_DT);
        t += FIXED_DT;
        let v1 = w.players[0].body.vel.x;
        let v2 = w.players[1].body.vel.x;
        if v1.abs() > 50.0 && v2.abs() > 50.0 {
            samples += 1;
            if v1.signum() == v2.signum() {
                same_dir += 1;
            }
        }
    }
    let frac = same_dir as f32 / samples.max(1) as f32;
    println!("same direction {same_dir}/{samples} = {frac:.2}");
    assert!(frac < 0.8, "the partner just copies the person ({frac:.2})");
    assert!(w.stats.kills > 10);
}

/// A downed person gets revived by the computer partner standing next to them.
#[test]
fn ai_revives_downed_partner() {
    let mut w = world(&[human(0), ai(2)], false, 9, Difficulty::Classic);
    run(&mut w, 8.0, idle);
    // knock the person down far from the partner
    w.players[0].body.pos = vec2(1500.0, w.ground());
    for _ in 0..10 {
        w.players[0].invuln = 0.0;
        w.hurt_player(0, 1, 1600.0, false);
    }
    assert!(!w.players[0].alive(), "person should be down");
    let mut t = 0.0;
    while t < 8.5 && !w.players[0].alive() {
        w.step(&[PlayerCmd::default(); 2], FIXED_DT);
        t += FIXED_DT;
    }
    println!("revived after {t:.2}s, revives {}", w.players[0].revives);
    assert!(w.players[0].alive(), "the partner should have revived the person");
    assert!(t < 8.0, "revive should come from the partner, not the 9 s timer ({t:.1}s)");
    // revived where they fell (the timer respawn would put them by the castle)
    assert!(w.players[0].body.pos.x > 1200.0, "revived in place, x={:.0}", w.players[0].body.pos.x);
}

/// Co-op damage rules: each hero takes its own hits; the run is lost only
/// when both are down, and a lone downed hero comes back by the timer.
#[test]
fn coop_damage_and_respawn() {
    let mut w = world(&[human(0), human(1)], false, 4, Difficulty::Classic);
    run(&mut w, 2.0, idle);
    let hp1 = w.players[1].hp;
    w.players[0].invuln = 0.0;
    w.hurt_player(0, 2, w.players[0].body.pos.x + 40.0, false);
    assert_eq!(w.players[1].hp, hp1, "P2 must not share P1's damage");
    assert!(w.players[0].hp < w.bal.player.max_hp);
    // P1 down, P2 far away: P1 returns by the timer, game goes on
    w.players[1].body.pos.x = 2200.0;
    for _ in 0..10 {
        w.players[0].invuln = 0.0;
        w.hurt_player(0, 1, 0.0, false);
    }
    assert!(!w.players[0].alive());
    let mut t = 0.0;
    while t < 12.0 && !w.players[0].alive() {
        w.step(&[PlayerCmd::default(); 2], FIXED_DT);
        t += FIXED_DT;
        assert!(w.outcome.is_none(), "one hero down must not end the game");
    }
    assert!(w.players[0].alive(), "timer respawn");
    // both down -> defeat
    for pi in 0..2 {
        for _ in 0..10 {
            w.players[pi].invuln = 0.0;
            w.hurt_player(pi, 1, 0.0, false);
        }
    }
    run(&mut w, 4.0, idle);
    assert_eq!(w.outcome, Some(Outcome::DefeatHero));
}

#[test]
fn solo_death_is_final() {
    let mut w = world(&[human(0)], false, 2, Difficulty::Classic);
    run(&mut w, 1.0, idle);
    for _ in 0..10 {
        w.players[0].invuln = 0.0;
        w.hurt_player(0, 1, 0.0, false);
    }
    run(&mut w, 4.0, idle);
    assert_eq!(w.outcome, Some(Outcome::DefeatHero));
}

/// During the tutorial the partner follows quietly instead of playing for you.
#[test]
fn ai_follows_during_tutorial() {
    let mut w = world(&[human(0), ai(2)], true, 6, Difficulty::Classic);
    assert_eq!(w.waves.stage, Stage::Tutorial);
    run(&mut w, 6.0, |_, i| {
        let mut c = PlayerCmd::default();
        if i == 0 {
            c.move_x = 1.0;
        }
        c
    });
    let gap = (w.players[0].body.pos.x - w.players[1].body.pos.x).abs();
    println!("gap after walking: {gap:.0}");
    assert!(gap < 420.0, "partner should follow ({gap:.0})");
    assert_eq!(w.brains[1].as_ref().unwrap().goal, Goal::Follow);
}

/// The partner leaves the shared ultimate to the person for a while.
#[test]
fn ai_leaves_ultimate_to_person_first() {
    let mut w = world(&[human(0), ai(2)], false, 8, Difficulty::Classic);
    run(&mut w, 20.0, idle);
    w.ult.charge = 100.0;
    w.ult.ready_t = 0.0;
    w.step(&[PlayerCmd::default(); 2], FIXED_DT);
    assert!(!w.ult.active, "AI must not grab the ultimate immediately");
}
