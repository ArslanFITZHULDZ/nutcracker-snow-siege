//! Input manager: abstract game actions fed by keyboard, mouse, multi-touch
//! (virtual joysticks + drawn buttons) and gamepads. Game logic only reads
//! actions.
//!
//! Two layers:
//! * global actions (`down`/`pressed`) drive menus, pause and the solo game;
//! * per-player commands (`cmds[0]`, `cmds[1]`) drive the heroes. In solo and
//!   "player + computer" modes `cmds[0]` mirrors the global actions. In the
//!   two-player mode the keyboard is split in halves, the touch screen in two
//!   zones and gamepads are assigned to players.

use crate::platform;
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Jump,
    Shoot,
    Slash,
    Slide,
    Collect,
    Build,
    SelectNext,
    Select1,
    Select2,
    Select3,
    Roll,
    Ult,
    Pause,
    Confirm,
    Back,
    Up,
    Down,
    Left,
    Right,
    Skip,
}

pub const ACTION_COUNT: usize = 20;

impl Action {
    fn idx(self) -> usize {
        self as usize
    }
}

/// Actions that are single taps: they must survive until a fixed physics tick
/// consumes them, even if a rendered frame contains no tick.
pub const TAP_ACTIONS: [Action; 11] = [
    Action::Jump,
    Action::Slash,
    Action::Slide,
    Action::Build,
    Action::SelectNext,
    Action::Select1,
    Action::Select2,
    Action::Select3,
    Action::Roll,
    Action::Ult,
    Action::Collect,
];

/// What one hero wants to do during one simulation tick. Produced by the
/// input manager for humans and by `ai::AiBrain` for the computer partner.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerCmd {
    pub move_x: f32,
    pub move_y: f32,
    down: [bool; ACTION_COUNT],
    prev: [bool; ACTION_COUNT],
}

impl PlayerCmd {
    /// A fresh command whose edges are relative to `prev` (what was held last tick).
    pub fn after(prev: &PlayerCmd) -> PlayerCmd {
        PlayerCmd {
            move_x: 0.0,
            move_y: 0.0,
            down: [false; ACTION_COUNT],
            prev: prev.down,
        }
    }
    pub fn down(&self, a: Action) -> bool {
        self.down[a.idx()]
    }
    pub fn pressed(&self, a: Action) -> bool {
        self.down[a.idx()] && !self.prev[a.idx()]
    }
    pub fn released(&self, a: Action) -> bool {
        !self.down[a.idx()] && self.prev[a.idx()]
    }
    pub fn set(&mut self, a: Action, v: bool) {
        self.down[a.idx()] = v;
    }
    pub fn or(&mut self, a: Action, v: bool) {
        self.down[a.idx()] |= v;
    }
    /// Start a new frame of input: remember what was held, clear the rest.
    pub fn roll_over(&mut self) {
        self.prev = self.down;
        self.down = [false; ACTION_COUNT];
        self.move_x = 0.0;
        self.move_y = 0.0;
    }
    /// After a tick has seen the edges, later ticks of the same frame must not.
    pub fn consume_edges(&mut self) {
        self.prev = self.down;
    }
    /// Replay a press that happened between two fixed ticks.
    pub fn inject_pressed(&mut self, a: Action) {
        self.prev[a.idx()] = false;
        self.down[a.idx()] = true;
    }
    pub fn any_down(&self) -> bool {
        self.down.iter().any(|d| *d) || self.move_x.abs() > 0.2
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Touch,
    Gamepad,
}

/// Touch buttons drawn on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchButton {
    Shoot,
    Jump,
    Slash,
    Slide,
    Collect,
    Roll,
    Build,
    Select,
    Ult,
    Pause,
    Skip,
}

impl TouchButton {
    pub fn action(self) -> Action {
        match self {
            TouchButton::Shoot => Action::Shoot,
            TouchButton::Jump => Action::Jump,
            TouchButton::Slash => Action::Slash,
            TouchButton::Slide => Action::Slide,
            TouchButton::Collect => Action::Collect,
            TouchButton::Roll => Action::Roll,
            TouchButton::Build => Action::Build,
            TouchButton::Select => Action::SelectNext,
            TouchButton::Ult => Action::Ult,
            TouchButton::Pause => Action::Pause,
            TouchButton::Skip => Action::Skip,
        }
    }
}

/// Owner of a touch button: player 0, player 1 or the whole game.
pub const OWNER_GLOBAL: u8 = 2;

#[derive(Clone, Copy, Debug)]
pub struct TouchButtonState {
    pub kind: TouchButton,
    pub owner: u8,
    pub center: Vec2,
    pub radius: f32,
    pub visible: bool,
    pub highlight: bool,
    pub held: bool,
    pub flash: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Joystick {
    pub id: Option<u64>,
    pub origin: Vec2,
    pub knob: Vec2,
    pub value: Vec2,
    pub rest: Vec2,
    /// touches starting inside this x range grab the stick
    pub zone: (f32, f32),
}

impl Joystick {
    fn new(rest: Vec2, zone: (f32, f32)) -> Joystick {
        Joystick {
            id: None,
            origin: rest,
            knob: rest,
            value: Vec2::ZERO,
            rest,
            zone,
        }
    }
}

/// Mapping from window pixels to the 1280×720 virtual canvas.
#[derive(Clone, Copy, Debug)]
pub struct ScreenMap {
    pub offset: Vec2,
    pub scale: f32,
}

impl ScreenMap {
    pub fn to_virtual(&self, p: Vec2) -> Vec2 {
        (p - self.offset) / self.scale
    }
}

pub struct Input {
    down: [bool; ACTION_COUNT],
    prev: [bool; ACTION_COUNT],
    pub move_x: f32,
    pub move_y: f32,
    pub device: Device,
    pub pointer: Vec2,
    pub pointer_pressed: bool,
    pub pointer_down: bool,
    pub taps: Vec<Vec2>,
    pub touch_enabled: bool,
    pub buttons: Vec<TouchButtonState>,
    pub joysticks: [Joystick; 2],
    touch_owner: Vec<(u64, usize)>,
    /// touches whose start we have processed (a whole tap can begin and end
    /// between two frames on a slow device: then only `Ended` is reported)
    seen_touches: Vec<u64>,
    pub touch_scale: f32,
    pub gameplay_touch: bool,
    pub any_pressed: bool,
    /// Two humans share the device (split keyboard / touch zones / pads).
    pub dual: bool,
    /// Per-player commands for this frame.
    pub cmds: [PlayerCmd; 2],
    /// Gamepads seen this frame.
    pub pads_connected: u32,
}

const VW: f32 = 1280.0;
const VH: f32 = 720.0;

impl Input {
    pub fn new() -> Input {
        let touch = platform::is_touch_device();
        simulate_mouse_with_touch(false);
        let mut i = Input {
            down: [false; ACTION_COUNT],
            prev: [false; ACTION_COUNT],
            move_x: 0.0,
            move_y: 0.0,
            device: if touch {
                Device::Touch
            } else {
                Device::Keyboard
            },
            pointer: Vec2::ZERO,
            pointer_pressed: false,
            pointer_down: false,
            taps: Vec::new(),
            touch_enabled: touch,
            buttons: Vec::new(),
            joysticks: [
                Joystick::new(vec2(190.0, 560.0), (-400.0, VW * 0.5)),
                Joystick::new(vec2(800.0, 590.0), (VW * 0.5, 950.0)),
            ],
            touch_owner: Vec::new(),
            seen_touches: Vec::new(),
            touch_scale: 1.0,
            gameplay_touch: false,
            any_pressed: false,
            dual: false,
            cmds: [PlayerCmd::default(); 2],
            pads_connected: 0,
        };
        i.layout(1.0);
        i
    }

    /// Switch between one and two human players (re-lays out touch controls).
    pub fn set_dual(&mut self, dual: bool) {
        if self.dual != dual {
            self.dual = dual;
            self.touch_owner.clear();
            self.layout(self.touch_scale);
        }
    }

    /// Lay out touch buttons. `scale` from settings.
    pub fn layout(&mut self, scale: f32) {
        self.touch_scale = scale;
        let s = scale;
        let mk = |kind, owner: u8, anchor: Vec2, dx: f32, dy: f32, r: f32| TouchButtonState {
            kind,
            owner,
            center: anchor + vec2(dx, dy) * s,
            radius: r * s,
            visible: true,
            highlight: false,
            held: false,
            flash: 0.0,
        };
        let mut b = Vec::new();
        if !self.dual {
            // one player: everything around the right thumb
            let anchor = vec2(VW - 20.0, VH - 20.0);
            b.push(mk(TouchButton::Shoot, 0, anchor, -100.0, -100.0, 70.0));
            b.push(mk(TouchButton::Jump, 0, anchor, -235.0, -60.0, 56.0));
            b.push(mk(TouchButton::Slash, 0, anchor, -80.0, -245.0, 46.0));
            b.push(mk(TouchButton::Slide, 0, anchor, -350.0, -50.0, 44.0));
            b.push(mk(TouchButton::Collect, 0, anchor, -225.0, -195.0, 46.0));
            b.push(mk(TouchButton::Roll, 0, anchor, -335.0, -165.0, 42.0));
            b.push(mk(TouchButton::Build, 0, anchor, -190.0, -320.0, 42.0));
            b.push(mk(TouchButton::Select, 0, anchor, -295.0, -300.0, 32.0));
            b.push(mk(TouchButton::Ult, 0, anchor, -70.0, -380.0, 48.0));
            self.joysticks[0] = Joystick::new(vec2(190.0, 560.0), (-400.0, VW * 0.5));
        } else {
            // two players: each half of the screen is a small controller with
            // the stick on the left and the buttons on the right of that half
            for (owner, ox) in [(0u8, 0.0f32), (1u8, VW * 0.5)] {
                let a = vec2(ox + VW * 0.5 - 14.0, VH - 14.0);
                b.push(mk(TouchButton::Shoot, owner, a, -74.0, -76.0, 56.0));
                b.push(mk(TouchButton::Jump, owner, a, -190.0, -44.0, 46.0));
                b.push(mk(TouchButton::Slash, owner, a, -58.0, -196.0, 40.0));
                b.push(mk(TouchButton::Slide, owner, a, -286.0, -36.0, 36.0));
                b.push(mk(TouchButton::Collect, owner, a, -170.0, -150.0, 40.0));
                b.push(mk(TouchButton::Roll, owner, a, -262.0, -122.0, 34.0));
                b.push(mk(TouchButton::Build, owner, a, -150.0, -252.0, 36.0));
                b.push(mk(TouchButton::Select, owner, a, -234.0, -214.0, 26.0));
                b.push(mk(TouchButton::Ult, owner, a, -50.0, -296.0, 36.0));
            }
            self.joysticks[0] = Joystick::new(vec2(150.0, 590.0), (-400.0, 330.0));
            self.joysticks[1] = Joystick::new(vec2(790.0, 590.0), (VW * 0.5, 970.0));
        }
        b.push(TouchButtonState {
            kind: TouchButton::Pause,
            owner: OWNER_GLOBAL,
            center: if self.dual {
                vec2(VW * 0.5, 196.0)
            } else {
                vec2(VW - 46.0, 46.0)
            },
            radius: 30.0,
            visible: true,
            highlight: false,
            held: false,
            flash: 0.0,
        });
        b.push(TouchButtonState {
            kind: TouchButton::Skip,
            owner: OWNER_GLOBAL,
            center: if self.dual {
                vec2(VW * 0.5 + 76.0, 196.0)
            } else {
                vec2(VW - 120.0, 46.0)
            },
            radius: 30.0,
            visible: false,
            highlight: false,
            held: false,
            flash: 0.0,
        });
        self.buttons = b;
    }

    pub fn button_mut(&mut self, kind: TouchButton) -> Option<&mut TouchButtonState> {
        self.buttons.iter_mut().find(|b| b.kind == kind)
    }

    pub fn update(&mut self, map: &ScreenMap, dt: f32) {
        self.prev = self.down;
        self.down = [false; ACTION_COUNT];
        self.taps.clear();
        self.any_pressed = false;
        for c in self.cmds.iter_mut() {
            c.roll_over();
        }
        let mut mx = 0.0f32;
        let mut my = 0.0f32;
        let mut pmx = [0.0f32; 2];
        let mut pmy = [0.0f32; 2];

        // ---------------------------------------------------------- keyboard
        let k = |codes: &[KeyCode]| codes.iter().any(|c| is_key_down(*c));
        let kb_any = !get_keys_down().is_empty();
        if kb_any {
            self.device = Device::Keyboard;
        }
        if k(&[KeyCode::A, KeyCode::Left]) {
            mx -= 1.0;
        }
        if k(&[KeyCode::D, KeyCode::Right]) {
            mx += 1.0;
        }
        if k(&[KeyCode::W, KeyCode::Up]) {
            my -= 1.0;
        }
        if k(&[KeyCode::S, KeyCode::Down]) {
            my += 1.0;
        }
        let mouse_play = !self.dual;
        self.set(Action::Jump, k(&[KeyCode::Space, KeyCode::W, KeyCode::Up]));
        self.set(
            Action::Shoot,
            k(&[KeyCode::J]) || (mouse_play && is_mouse_button_down(MouseButton::Left)),
        );
        self.set(
            Action::Slash,
            k(&[KeyCode::K]) || (mouse_play && is_mouse_button_down(MouseButton::Right)),
        );
        self.set(
            Action::Slide,
            k(&[KeyCode::LeftShift, KeyCode::RightShift, KeyCode::L]),
        );
        self.set(Action::Collect, k(&[KeyCode::E]));
        self.set(Action::Build, k(&[KeyCode::Q]));
        self.set(Action::Select1, k(&[KeyCode::Key1, KeyCode::Kp1]));
        self.set(Action::Select2, k(&[KeyCode::Key2, KeyCode::Kp2]));
        self.set(Action::Select3, k(&[KeyCode::Key3, KeyCode::Kp3]));
        self.set(Action::SelectNext, k(&[KeyCode::Tab]));
        self.set(Action::Roll, k(&[KeyCode::R]));
        self.set(Action::Ult, k(&[KeyCode::F]));
        self.set(
            Action::Pause,
            if self.dual {
                k(&[KeyCode::Escape])
            } else {
                k(&[KeyCode::Escape, KeyCode::P])
            },
        );
        self.set(
            Action::Confirm,
            k(&[KeyCode::Enter, KeyCode::KpEnter, KeyCode::Space]),
        );
        self.set(Action::Back, k(&[KeyCode::Escape, KeyCode::Backspace]));
        self.set(Action::Up, k(&[KeyCode::W, KeyCode::Up]));
        self.set(Action::Down, k(&[KeyCode::S, KeyCode::Down]));
        self.set(Action::Left, k(&[KeyCode::A, KeyCode::Left]));
        self.set(Action::Right, k(&[KeyCode::D, KeyCode::Right]));
        self.set(Action::Skip, k(&[KeyCode::Tab]));

        if self.dual {
            // split keyboard: player 1 on the left half, player 2 on the right
            for (pi, keys) in [(0usize, &P1_KEYS), (1usize, &P2_KEYS)] {
                let c = &mut self.cmds[pi];
                if k(keys.left) {
                    pmx[pi] -= 1.0;
                }
                if k(keys.right) {
                    pmx[pi] += 1.0;
                }
                if k(keys.down) {
                    pmy[pi] += 1.0;
                }
                if k(keys.jump) {
                    pmy[pi] -= 1.0;
                }
                c.set(Action::Jump, k(keys.jump));
                c.set(Action::Shoot, k(keys.shoot));
                c.set(Action::Slash, k(keys.slash));
                c.set(Action::Slide, k(keys.slide));
                c.set(Action::Collect, k(keys.collect));
                c.set(Action::Build, k(keys.build));
                c.set(Action::SelectNext, k(keys.select));
                c.set(Action::Roll, k(keys.roll));
                c.set(Action::Ult, k(keys.ult));
                c.set(Action::Select1, k(keys.select_n[0]));
                c.set(Action::Select2, k(keys.select_n[1]));
                c.set(Action::Select3, k(keys.select_n[2]));
            }
        }

        // ---------------------------------------------------------- mouse
        let (px, py) = mouse_position();
        let mp = map.to_virtual(vec2(px, py));
        if (mp - self.pointer).length_squared() > 4.0 && self.device == Device::Gamepad {
            self.device = Device::Keyboard;
        }
        self.pointer = mp;
        self.pointer_pressed = is_mouse_button_pressed(MouseButton::Left);
        self.pointer_down = is_mouse_button_down(MouseButton::Left);
        if self.pointer_pressed {
            self.taps.push(mp);
            if self.device == Device::Touch && touches().is_empty() {
                self.device = Device::Keyboard;
            }
        }

        // ---------------------------------------------------------- touch
        // macroquad reports touches in physical pixels while screen_width()
        // and mouse_position() are logical: normalise, or every touch on a
        // high-DPI phone lands devicePixelRatio times too far right/down
        let dpi = macroquad::miniquad::window::dpi_scale().max(0.1);
        let ts: Vec<Touch> = touches()
            .into_iter()
            .map(|mut t| {
                t.position /= dpi;
                t
            })
            .collect();
        if !ts.is_empty() {
            self.device = Device::Touch;
            self.touch_enabled = true;
        }
        for b in self.buttons.iter_mut() {
            b.held = false;
            b.flash = (b.flash - dt * 4.0).max(0.0);
        }
        for t in &ts {
            let p = map.to_virtual(t.position);
            let quick = t.phase == TouchPhase::Ended && !self.seen_touches.contains(&t.id);
            let phase = if quick { TouchPhase::Started } else { t.phase };
            if !self.seen_touches.contains(&t.id) {
                self.seen_touches.push(t.id);
            }
            match phase {
                TouchPhase::Started => {
                    self.taps.push(p);
                    self.pointer = p;
                    self.pointer_pressed = true;
                    if self.gameplay_touch {
                        // buttons first: the nearest visible one under the finger
                        let mut hit: Option<(usize, f32)> = None;
                        for (bi, b) in self.buttons.iter().enumerate() {
                            let d = p.distance(b.center);
                            if b.visible
                                && d < b.radius * 1.25
                                && hit.map(|h| d < h.1).unwrap_or(true)
                            {
                                hit = Some((bi, d));
                            }
                        }
                        if let Some((bi, _)) = hit {
                            self.touch_owner.push((t.id, bi));
                            self.buttons[bi].flash = 1.0;
                            platform::vibrate(8);
                        } else {
                            let n = if self.dual { 2 } else { 1 };
                            for j in self.joysticks.iter_mut().take(n) {
                                if j.id.is_none() && p.x >= j.zone.0 && p.x < j.zone.1 {
                                    j.id = Some(t.id);
                                    j.origin = p;
                                    j.knob = p;
                                    break;
                                }
                            }
                        }
                    }
                }
                TouchPhase::Moved | TouchPhase::Stationary => {}
                TouchPhase::Ended | TouchPhase::Cancelled => {}
            }
            if quick {
                // the button stays pressed for this one frame (owner entries of
                // finished touches are dropped next frame); a stick grabbed
                // and released at once stays neutral
                for j in self.joysticks.iter_mut() {
                    if j.id == Some(t.id) {
                        j.id = None;
                        j.value = Vec2::ZERO;
                    }
                }
                continue;
            }
            match t.phase {
                TouchPhase::Started | TouchPhase::Moved | TouchPhase::Stationary => {}
                TouchPhase::Ended | TouchPhase::Cancelled => {
                    self.touch_owner.retain(|o| o.0 != t.id);
                    for j in self.joysticks.iter_mut() {
                        if j.id == Some(t.id) {
                            j.id = None;
                            j.value = Vec2::ZERO;
                        }
                    }
                }
            }
            let alive = !matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled);
            for j in self.joysticks.iter_mut() {
                if j.id == Some(t.id) && alive {
                    let r = 95.0 * self.touch_scale;
                    let d = p - j.origin;
                    let len = d.length();
                    let clamped = if len > r { d / len * r } else { d };
                    // drag the base along when pulled far (floating stick)
                    if len > r * 1.6 {
                        j.origin = p - d / len * r * 1.6;
                    }
                    j.knob = j.origin + clamped;
                    j.value = clamped / r;
                }
            }
            if alive {
                self.pointer_down = true;
            }
        }
        // sticks whose finger vanished without an end event
        for j in self.joysticks.iter_mut() {
            if let Some(id) = j.id {
                if !ts.iter().any(|t| t.id == id) {
                    j.id = None;
                    j.value = Vec2::ZERO;
                }
            }
        }
        self.touch_owner
            .retain(|o| ts.iter().any(|t| t.id == o.0));
        self.seen_touches.retain(|id| {
            ts.iter()
                .any(|t| t.id == *id && !matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled))
        });
        let owners: Vec<usize> = self.touch_owner.iter().map(|o| o.1).collect();
        for bi in owners {
            let Some(b) = self.buttons.get_mut(bi) else {
                continue;
            };
            b.held = true;
            let a = b.kind.action();
            if b.owner == OWNER_GLOBAL || !self.dual {
                self.down[a.idx()] = true;
            } else {
                self.cmds[b.owner as usize].set(a, true);
            }
        }
        let stick = |v: Vec2| -> (f32, f32) {
            let mut x = 0.0;
            let mut y = 0.0;
            if v.x.abs() > 0.22 {
                x = v.x.signum() * ((v.x.abs() - 0.22) / 0.78).clamp(0.35, 1.0);
            }
            if v.y < -0.75 {
                y = -1.0;
            } else if v.y > 0.75 {
                y = 1.0;
            }
            (x, y)
        };
        if self.dual {
            for pi in 0..2 {
                if self.joysticks[pi].id.is_some() {
                    let (x, y) = stick(self.joysticks[pi].value);
                    pmx[pi] += x;
                    pmy[pi] += y;
                }
            }
        } else if self.joysticks[0].id.is_some() {
            let (x, y) = stick(self.joysticks[0].value);
            mx += x;
            if y < 0.0 {
                my -= 1.0;
            }
        }

        // ---------------------------------------------------------- gamepads
        let n_pads = platform::gamepad_count().min(2);
        self.pads_connected = n_pads;
        for pad_i in 0..n_pads {
            let (pad, axes) = platform::gamepad(pad_i);
            if pad != 0 || axes[0].abs() > 0.4 || axes[1].abs() > 0.4 {
                self.device = Device::Gamepad;
            }
            if pad == 0 && axes[0].abs() <= 0.25 && axes[1].abs() <= 0.6 {
                continue;
            }
            use platform::pad::*;
            let b = |m: u32| pad & m != 0;
            let mut px_ = 0.0;
            let mut py_ = 0.0;
            if axes[0].abs() > 0.25 {
                px_ += axes[0];
            }
            if b(LEFT) {
                px_ -= 1.0;
            }
            if b(RIGHT) {
                px_ += 1.0;
            }
            if b(UP) || axes[1] < -0.6 {
                py_ -= 1.0;
            }
            if b(DOWN) || axes[1] > 0.6 {
                py_ += 1.0;
            }
            // menus answer to every pad
            self.or(Action::Confirm, b(A));
            self.or(Action::Back, b(B));
            self.or(Action::Up, b(UP) || axes[1] < -0.6);
            self.or(Action::Down, b(DOWN) || axes[1] > 0.6);
            self.or(Action::Left, b(LEFT) || axes[0] < -0.6);
            self.or(Action::Right, b(RIGHT) || axes[0] > 0.6);
            self.or(Action::Pause, b(START));
            self.or(Action::Skip, b(SELECT));
            let fill = |c: &mut PlayerCmd| {
                c.or(Action::Jump, b(A));
                c.or(Action::Shoot, b(X));
                c.or(Action::Slide, b(B));
                c.or(Action::Slash, b(Y));
                c.or(Action::Build, b(RB));
                c.or(Action::SelectNext, b(LB));
                c.or(Action::Roll, b(RT));
                c.or(Action::Collect, b(LT));
                c.or(Action::Ult, b(UP) && b(RB) || b(SELECT));
            };
            if self.dual {
                // one pad: it belongs to player 2 (player 1 keeps the keyboard);
                // two pads: one each
                let owner = if n_pads == 1 { 1 } else { pad_i as usize };
                fill(&mut self.cmds[owner]);
                pmx[owner] += px_;
                pmy[owner] += py_;
            } else {
                let mut c = PlayerCmd::default();
                fill(&mut c);
                for a in GAMEPLAY_ACTIONS {
                    self.or(a, c.down(a));
                }
                mx += px_;
                my += py_;
            }
        }

        self.move_x = mx.clamp(-1.0, 1.0);
        self.move_y = my.clamp(-1.0, 1.0);
        if self.dual {
            for pi in 0..2 {
                self.cmds[pi].move_x = pmx[pi].clamp(-1.0, 1.0);
                self.cmds[pi].move_y = pmy[pi].clamp(-1.0, 1.0);
            }
        } else {
            let c = &mut self.cmds[0];
            for a in GAMEPLAY_ACTIONS {
                c.set(a, self.down[a.idx()]);
            }
            c.move_x = self.move_x;
            c.move_y = self.move_y;
        }
        self.any_pressed = (0..ACTION_COUNT).any(|i| self.down[i] && !self.prev[i])
            || !self.taps.is_empty()
            || self
                .cmds
                .iter()
                .any(|c| GAMEPLAY_ACTIONS.iter().any(|a| c.pressed(*a)));
    }

    fn set(&mut self, a: Action, v: bool) {
        self.down[a.idx()] = v;
    }
    fn or(&mut self, a: Action, v: bool) {
        self.down[a.idx()] |= v;
    }

    /// Inject an action (development autopilot / automated tests).
    pub fn inject(&mut self, a: Action) {
        self.down[a.idx()] = true;
        if !self.prev[a.idx()] {
            self.any_pressed = true;
        }
        if GAMEPLAY_ACTIONS.contains(&a) {
            self.cmds[0].set(a, true);
        }
    }

    pub fn inject_move(&mut self, x: f32) {
        self.move_x = x.clamp(-1.0, 1.0);
        self.cmds[0].move_x = self.move_x;
        if x < -0.3 {
            self.down[Action::Left.idx()] = true;
        } else if x > 0.3 {
            self.down[Action::Right.idx()] = true;
        }
    }

    pub fn down(&self, a: Action) -> bool {
        self.down[a.idx()]
    }
    pub fn pressed(&self, a: Action) -> bool {
        self.down[a.idx()] && !self.prev[a.idx()]
    }
    pub fn released(&self, a: Action) -> bool {
        !self.down[a.idx()] && self.prev[a.idx()]
    }

    /// Clear all edge state (e.g. after a scene change) so held keys do not leak.
    pub fn consume_all(&mut self) {
        self.prev = self.down;
        self.taps.clear();
        self.pointer_pressed = false;
        for c in self.cmds.iter_mut() {
            c.consume_edges();
        }
    }

    pub fn show_touch(&self) -> bool {
        self.touch_enabled && self.device == Device::Touch
    }

    /// Human label for an action on the active device; touch labels are localized keys.
    /// In the two-player mode keyboard labels describe player 1.
    pub fn label(&self, a: Action) -> (&'static str, bool) {
        if self.dual && self.device == Device::Keyboard {
            return (key_label(0, a), false);
        }
        match self.device {
            Device::Keyboard => (
                match a {
                    Action::Jump => "Space",
                    Action::Shoot => "J / LMB",
                    Action::Slash => "K",
                    Action::Slide => "Shift",
                    Action::Collect => "E",
                    Action::Build => "Q",
                    Action::SelectNext | Action::Select1 | Action::Select2 | Action::Select3 => {
                        "1 / 2 / 3"
                    }
                    Action::Roll => "R",
                    Action::Ult => "F",
                    Action::Pause => "Esc",
                    Action::Left | Action::Right => "A / D",
                    Action::Skip => "Tab",
                    _ => "Enter",
                },
                false,
            ),
            Device::Gamepad => (
                match a {
                    Action::Jump => "(A)",
                    Action::Shoot => "(X)",
                    Action::Slash => "(Y)",
                    Action::Slide => "(B)",
                    Action::Collect => "LT",
                    Action::Build => "RB",
                    Action::SelectNext | Action::Select1 | Action::Select2 | Action::Select3 => {
                        "LB"
                    }
                    Action::Roll => "RT",
                    Action::Ult => "Select",
                    Action::Pause => "Start",
                    Action::Left | Action::Right => "Stick",
                    Action::Skip => "Select",
                    _ => "(A)",
                },
                false,
            ),
            Device::Touch => (
                match a {
                    Action::Jump => "btn_jump",
                    Action::Shoot => "btn_shoot",
                    Action::Slash => "btn_slash",
                    Action::Slide => "btn_slide",
                    Action::Collect => "btn_collect",
                    Action::Build => "btn_build",
                    Action::SelectNext | Action::Select1 | Action::Select2 | Action::Select3 => {
                        "btn_select"
                    }
                    Action::Roll => "btn_roll",
                    Action::Ult => "btn_ult",
                    Action::Left | Action::Right => "btn_joystick",
                    Action::Skip => "btn_skip",
                    _ => "btn_jump",
                },
                true,
            ),
        }
    }
}

impl Default for Input {
    fn default() -> Self {
        Self::new()
    }
}

/// Actions a hero performs (as opposed to menu navigation).
pub const GAMEPLAY_ACTIONS: [Action; 12] = [
    Action::Jump,
    Action::Shoot,
    Action::Slash,
    Action::Slide,
    Action::Collect,
    Action::Build,
    Action::SelectNext,
    Action::Select1,
    Action::Select2,
    Action::Select3,
    Action::Roll,
    Action::Ult,
];

/// Keyboard half for one player in the two-player mode.
pub struct KeySet {
    pub left: &'static [KeyCode],
    pub right: &'static [KeyCode],
    pub down: &'static [KeyCode],
    pub jump: &'static [KeyCode],
    pub shoot: &'static [KeyCode],
    pub slash: &'static [KeyCode],
    pub slide: &'static [KeyCode],
    pub collect: &'static [KeyCode],
    pub build: &'static [KeyCode],
    pub select: &'static [KeyCode],
    pub select_n: [&'static [KeyCode]; 3],
    pub roll: &'static [KeyCode],
    pub ult: &'static [KeyCode],
}

pub const P1_KEYS: KeySet = KeySet {
    left: &[KeyCode::A],
    right: &[KeyCode::D],
    down: &[KeyCode::S],
    jump: &[KeyCode::W, KeyCode::Space],
    shoot: &[KeyCode::F],
    slash: &[KeyCode::G],
    slide: &[KeyCode::LeftShift],
    collect: &[KeyCode::E],
    build: &[KeyCode::Q],
    select: &[KeyCode::C],
    select_n: [&[KeyCode::Key1], &[KeyCode::Key2], &[KeyCode::Key3]],
    roll: &[KeyCode::R],
    ult: &[KeyCode::V],
};

pub const P2_KEYS: KeySet = KeySet {
    left: &[KeyCode::Left],
    right: &[KeyCode::Right],
    down: &[KeyCode::Down],
    jump: &[KeyCode::Up, KeyCode::Kp0],
    shoot: &[KeyCode::K, KeyCode::Kp1],
    slash: &[KeyCode::L, KeyCode::Kp2],
    slide: &[KeyCode::J, KeyCode::Kp3],
    collect: &[KeyCode::I, KeyCode::Kp4],
    build: &[KeyCode::O, KeyCode::Kp5],
    select: &[KeyCode::U, KeyCode::Kp7],
    select_n: [&[KeyCode::Key8], &[KeyCode::Key9], &[KeyCode::Key0]],
    roll: &[KeyCode::P, KeyCode::Kp6],
    ult: &[KeyCode::M, KeyCode::Kp8],
};

/// Key names for the split keyboard (controls page, tutorial prompts).
pub fn key_label(player: usize, a: Action) -> &'static str {
    if player == 0 {
        match a {
            Action::Left | Action::Right => "A / D",
            Action::Jump => "W",
            Action::Down => "S",
            Action::Shoot => "F",
            Action::Slash => "G",
            Action::Slide => "L-Shift",
            Action::Collect => "E",
            Action::Build => "Q",
            Action::SelectNext | Action::Select1 | Action::Select2 | Action::Select3 => "C / 1-3",
            Action::Roll => "R",
            Action::Ult => "V",
            Action::Skip => "Tab",
            _ => "Esc",
        }
    } else {
        match a {
            Action::Left | Action::Right => "← / →",
            Action::Jump => "↑ / Num0",
            Action::Down => "↓",
            Action::Shoot => "K / Num1",
            Action::Slash => "L / Num2",
            Action::Slide => "J / Num3",
            Action::Collect => "I / Num4",
            Action::Build => "O / Num5",
            Action::SelectNext | Action::Select1 | Action::Select2 | Action::Select3 => {
                "U / Num7 / 8-0"
            }
            Action::Roll => "P / Num6",
            Action::Ult => "M / Num8",
            Action::Skip => "Tab",
            _ => "Esc",
        }
    }
}
