//! Rendering: virtual 1280×720 canvas in a render target (dynamic resolution),
//! GLSL post-processing (film grain, vignette, flicker, scratches, grading),
//! sprite drawing with pivots / squash / strip deformation, and tint-mix
//! material for hit flashes and freezing.

use crate::assets::{Assets, Frame};
use crate::input::ScreenMap;
use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation};
use macroquad::prelude::*;

pub const VW: f32 = 1280.0;
pub const VH: f32 = 720.0;

pub mod palette {
    use macroquad::prelude::Color;
    pub const OLD_SNOW: Color = Color::new(0.910, 0.898, 0.851, 1.0); // #E8E5D9
    pub const ICE_FOG: Color = Color::new(0.612, 0.682, 0.733, 1.0); // #9CAEBB
    pub const WINTER_NIGHT: Color = Color::new(0.149, 0.235, 0.298, 1.0); // #263C4C
    pub const RED_COAT: Color = Color::new(0.639, 0.176, 0.208, 1.0); // #A32D35
    pub const OLD_GOLD: Color = Color::new(0.776, 0.627, 0.365, 1.0); // #C6A05D
    pub const INK: Color = Color::new(0.141, 0.137, 0.133, 1.0); // #242322
    pub const WARM: Color = Color::new(1.0, 0.82, 0.52, 1.0);
}

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying lowp vec2 uv;
varying lowp vec4 color;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    color = color0 / 255.0;
    uv = texcoord;
}
"#;

const POST_FRAGMENT: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying lowp vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
uniform vec4 params;   // time, grain, vignette, flicker
uniform vec4 grade;    // warmth (sunrise), frost flash, desaturate, scratches

float hash(vec2 p) {
    p = fract(p * vec2(0.1031, 0.1030));
    p += dot(p, p.yx + 33.33);
    return fract((p.x + p.y) * p.x);
}

void main() {
    float t = params.x;
    float frame = floor(t * 24.0);
    vec3 c = texture2D(Texture, uv).rgb;
    float l = dot(c, vec3(0.299, 0.587, 0.114));
    c = mix(c, vec3(l), grade.z);
    // gentle 1930s print tone: lifted ink, warm highlights
    c = c * 0.94 + 0.035;
    c *= vec3(1.015, 1.0, 0.975);
    // sunrise grading
    c = mix(c, c * vec3(1.18, 1.02, 0.86) + vec3(0.05, 0.02, 0.0), grade.x);
    // frost flash
    c = mix(c, vec3(0.92, 0.97, 1.0), grade.y);
    // vignette
    vec2 d = uv - 0.5;
    d.x *= 1.25;
    c *= clamp(1.0 - dot(d, d) * params.z * 1.35, 0.0, 1.0);
    // projector flicker
    c *= 1.0 + params.w * (hash(vec2(frame, 7.0)) - 0.5) * 0.07;
    // grain
    float n = hash(uv * vec2(1280.0, 720.0) + vec2(frame * 13.0, frame * 7.0));
    c += (n - 0.5) * params.y * 0.10;
    // scratches & dust
    if (grade.w > 0.0) {
        float sx = hash(vec2(frame, 1.0));
        float show = step(0.72, hash(vec2(frame, 3.0)));
        float line = smoothstep(0.0012, 0.0, abs(uv.x - sx)) * show;
        c = mix(c, c * 0.55, line * 0.55 * grade.w);
        vec2 dp = vec2(hash(vec2(frame, 5.0)), hash(vec2(frame, 9.0)));
        float dust = smoothstep(0.004, 0.0, length((uv - dp) * vec2(1.78, 1.0))) * step(0.6, hash(vec2(frame, 11.0)));
        c = mix(c, vec3(0.1), dust * 0.6 * grade.w);
    }
    gl_FragColor = vec4(c, 1.0);
}
"#;

/// Vertex colour = (target rgb, mix amount); sprite opacity comes from the texture only.
const MIX_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
void main() {
    vec4 t = texture2D(Texture, uv);
    gl_FragColor = vec4(color.rgb, t.a * color.a);
}
"#;

pub struct Renderer {
    pub rt: RenderTarget,
    pub rt_w: u32,
    pub rt_h: u32,
    post: Option<Material>,
    pub mix: Option<Material>,
    pub map: ScreenMap,
    pub render_scale: f32,
    /// render targets replaced by a resize; kept alive for a while because
    /// miniquad's texture-binding cache may still point at them
    retired: Vec<(RenderTarget, u32)>,
    pub post_enabled: bool,
    pub grain: f32,
    pub vignette: f32,
    pub flicker: f32,
    pub warmth: f32,
    pub frost: f32,
    pub scratches: f32,
    pub desaturate: f32,
}

fn make_rt(w: u32, h: u32) -> RenderTarget {
    let rt = render_target(w, h);
    rt.texture.set_filter(FilterMode::Linear);
    rt
}

impl Renderer {
    pub fn new() -> Renderer {
        let post = load_material(
            ShaderSource::Glsl {
                vertex: VERTEX,
                fragment: POST_FRAGMENT,
            },
            MaterialParams {
                uniforms: vec![
                    UniformDesc::new("params", UniformType::Float4),
                    UniformDesc::new("grade", UniformType::Float4),
                ],
                ..Default::default()
            },
        )
        .map_err(|e| {
            warn!("post shader failed: {:?}", e);
        })
        .ok();
        let mix = load_material(
            ShaderSource::Glsl {
                vertex: VERTEX,
                fragment: MIX_FRAGMENT,
            },
            MaterialParams {
                pipeline_params: PipelineParams {
                    color_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Value(BlendValue::SourceAlpha),
                        BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                    )),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .map_err(|e| {
            warn!("mix shader failed: {:?}", e);
        })
        .ok();
        let (w, h) = (VW as u32, VH as u32);
        Renderer {
            rt: make_rt(w, h),
            rt_w: w,
            rt_h: h,
            post,
            mix,
            map: ScreenMap {
                offset: Vec2::ZERO,
                scale: 1.0,
            },
            render_scale: 1.0,
            retired: Vec::new(),
            post_enabled: true,
            grain: 0.18,
            vignette: 0.35,
            flicker: 0.15,
            warmth: 0.0,
            frost: 0.0,
            scratches: 0.0,
            desaturate: 0.1,
        }
    }

    /// Recompute the letterbox and (re)create the render target if the scale changed.
    pub fn prepare(&mut self, scale: f32) {
        let sw = screen_width().max(1.0);
        let sh = screen_height().max(1.0);
        let s = (sw / VW).min(sh / VH);
        self.map = ScreenMap {
            offset: vec2((sw - VW * s) * 0.5, (sh - VH * s) * 0.5),
            scale: s,
        };
        // never render more pixels than the screen shows
        let max_scale = (s * 1.0).max(0.5);
        let scale = scale.min(max_scale).clamp(0.45, 1.5);
        let w = (VW * scale).round() as u32;
        let h = (VH * scale).round() as u32;
        for r in self.retired.iter_mut() {
            r.1 += 1;
        }
        self.retired.retain(|r| r.1 < 600);
        if (w as i32 - self.rt_w as i32).abs() > 8 {
            let old = std::mem::replace(&mut self.rt, make_rt(w, h));
            self.retired.push((old, 0));
            self.rt_w = w;
            self.rt_h = h;
        }
        self.render_scale = self.rt_w as f32 / VW;
    }

    fn camera_for(&self, rect: Rect) -> Camera2D {
        let mut cam = Camera2D::from_display_rect(rect);
        cam.render_target = Some(self.rt.clone());
        // render targets are stored bottom-up: flip so the final blit is upright
        cam.zoom.y = -cam.zoom.y;
        cam
    }

    /// World camera: `center` in world pixels, `zoom` ≥ 1 zooms in.
    pub fn begin_world(&self, center: Vec2, zoom: f32, rotation: f32) {
        let w = VW / zoom;
        let h = VH / zoom;
        let mut cam = self.camera_for(Rect::new(center.x - w / 2.0, center.y - h / 2.0, w, h));
        cam.rotation = rotation;
        set_camera(&cam);
    }

    /// UI camera: 1280×720 virtual pixels.
    pub fn begin_ui(&self) {
        set_camera(&self.camera_for(Rect::new(0.0, 0.0, VW, VH)));
    }

    pub fn clear(&self, c: Color) {
        clear_background(c);
    }

    /// Blit the canvas to the window (letterboxed 16:9) through the post shader.
    pub fn present(&self, time: f32, effects: f32) {
        set_default_camera();
        clear_background(Color::new(0.06, 0.06, 0.07, 1.0));
        let use_post = self.post_enabled && self.post.is_some();
        if use_post {
            let m = self.post.as_ref().unwrap();
            m.set_uniform(
                "params",
                vec4(
                    time % 1000.0,
                    self.grain * effects.max(0.3),
                    self.vignette,
                    self.flicker * effects,
                ),
            );
            m.set_uniform(
                "grade",
                vec4(
                    self.warmth,
                    self.frost,
                    self.desaturate,
                    self.scratches * effects,
                ),
            );
            gl_use_material(m);
        }
        let m = &self.map;
        draw_texture_ex(
            &self.rt.texture,
            m.offset.x,
            m.offset.y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(VW * m.scale, VH * m.scale)),
                ..Default::default()
            },
        );
        if use_post {
            gl_use_default_material();
        }
    }
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

// ------------------------------------------------------------------ sprite drawing

#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    pub scale: f32,
    pub sx: f32,
    pub sy: f32,
    pub flip: bool,
    pub rot: f32,
    pub color: Color,
    /// (rgb, amount) tint mix for flashes / freezing — needs the mix material
    pub mix: Option<Color>,
    /// horizontal sway applied to strips (top strip moves most): amplitude in px
    pub sway: f32,
    /// travelling wave across strips (capes, flags): (amplitude px, phase)
    pub wave: (f32, f32),
}

impl Default for Sprite {
    fn default() -> Self {
        Sprite {
            scale: 1.0,
            sx: 1.0,
            sy: 1.0,
            flip: false,
            rot: 0.0,
            color: WHITE,
            mix: None,
            sway: 0.0,
            wave: (0.0, 0.0),
        }
    }
}

impl Sprite {
    pub fn scaled(s: f32) -> Sprite {
        Sprite {
            scale: s,
            ..Default::default()
        }
    }
}

pub fn frame_size(f: &Frame, sp: &Sprite) -> Vec2 {
    vec2(
        f.rect.w * f.scale * sp.scale * sp.sx,
        f.rect.h * f.scale * sp.scale * sp.sy,
    )
}

/// Draw an atlas frame with its pivot at `pos`.
pub fn draw_frame(tex: &Texture2D, f: &Frame, pos: Vec2, sp: &Sprite) {
    let s = f.scale * sp.scale;
    let w = f.rect.w * s * sp.sx;
    let h = f.rect.h * s * sp.sy;
    let px = if sp.flip {
        f.rect.w - f.pivot.x
    } else {
        f.pivot.x
    } * s
        * sp.sx;
    let py = f.pivot.y * s * sp.sy;
    let x = pos.x - px;
    let y = pos.y - py;
    if sp.sway.abs() < 0.01 && sp.wave.0.abs() < 0.01 {
        draw_texture_ex(
            tex,
            x,
            y,
            sp.color,
            DrawTextureParams {
                dest_size: Some(vec2(w, h)),
                source: Some(f.rect),
                rotation: sp.rot,
                flip_x: sp.flip,
                flip_y: false,
                pivot: Some(pos),
            },
        );
        return;
    }
    // strip deformation (no rotation): hats sway, capes and flags wave
    let strips = 10;
    let sh = f.rect.h / strips as f32;
    for i in 0..strips {
        let t0 = i as f32 / strips as f32;
        let tc = (i as f32 + 0.5) / strips as f32;
        let top_weight = (1.0 - tc).powf(1.6);
        let wave = sp.wave.0 * (sp.wave.1 + tc * 5.0).sin() * tc;
        let dx = sp.sway * top_weight + wave;
        let src = Rect::new(f.rect.x, f.rect.y + i as f32 * sh, f.rect.w, sh + 0.6);
        draw_texture_ex(
            tex,
            x + dx,
            y + t0 * h,
            sp.color,
            DrawTextureParams {
                dest_size: Some(vec2(w, h / strips as f32 + 0.6 * s * sp.sy)),
                source: Some(src),
                rotation: 0.0,
                flip_x: sp.flip,
                flip_y: false,
                pivot: None,
            },
        );
    }
}

/// Look up and draw `atlas/frame`; uses the mix material when `sp.mix` is set.
pub fn sprite(
    assets: &Assets,
    r: &Renderer,
    atlas: &str,
    frame: &str,
    pos: Vec2,
    sp: &Sprite,
) -> bool {
    let Some((tex, f)) = assets.frame(atlas, frame) else {
        return false;
    };
    if let (Some(m), Some(mixc)) = (&r.mix, sp.mix) {
        // pass 1: the sprite itself; pass 2: a tinted silhouette on top
        draw_frame(tex, &f, pos, sp);
        gl_use_material(m);
        let mut s2 = *sp;
        s2.color = Color::new(mixc.r, mixc.g, mixc.b, mixc.a * sp.color.a);
        draw_frame(tex, &f, pos, &s2);
        gl_use_default_material();
    } else {
        draw_frame(tex, &f, pos, sp);
    }
    true
}

/// Draw a standalone texture tiled horizontally across [x0, x1].
pub fn tile_h(tex: &Texture2D, x0: f32, x1: f32, y: f32, scale: f32, offset: f32, color: Color) {
    let w = tex.width() * scale;
    let h = tex.height() * scale;
    let mut x = x0 - ((x0 - offset).rem_euclid(w));
    while x < x1 {
        draw_texture_ex(
            tex,
            x,
            y,
            color,
            DrawTextureParams {
                dest_size: Some(vec2(w + 1.0, h)),
                ..Default::default()
            },
        );
        x += w;
    }
}

/// Soft glow disc using the fx "glow" sprite.
pub fn glow(assets: &Assets, pos: Vec2, radius: f32, color: Color) {
    if let Some((tex, f)) = assets.frame("fx", "glow") {
        draw_texture_ex(
            tex,
            pos.x - radius,
            pos.y - radius,
            color,
            DrawTextureParams {
                dest_size: Some(vec2(radius * 2.0, radius * 2.0)),
                source: Some(f.rect),
                ..Default::default()
            },
        );
    }
}

/// 9-slice panel from the ui atlas.
pub fn nine_slice(assets: &Assets, name: &str, rect: Rect, margin: f32, color: Color) {
    let Some((tex, f)) = assets.frame("ui", name) else {
        return;
    };
    let m = margin;
    let sr = f.rect;
    let xs = [rect.x, rect.x + m, rect.x + rect.w - m, rect.x + rect.w];
    let ys = [rect.y, rect.y + m, rect.y + rect.h - m, rect.y + rect.h];
    let us = [sr.x, sr.x + m, sr.x + sr.w - m, sr.x + sr.w];
    let vs = [sr.y, sr.y + m, sr.y + sr.h - m, sr.y + sr.h];
    for j in 0..3 {
        for i in 0..3 {
            let dw = xs[i + 1] - xs[i];
            let dh = ys[j + 1] - ys[j];
            if dw <= 0.0 || dh <= 0.0 {
                continue;
            }
            draw_texture_ex(
                tex,
                xs[i],
                ys[j],
                color,
                DrawTextureParams {
                    dest_size: Some(vec2(dw, dh)),
                    source: Some(Rect::new(
                        us[i],
                        vs[j],
                        us[i + 1] - us[i],
                        vs[j + 1] - vs[j],
                    )),
                    ..Default::default()
                },
            );
        }
    }
}

pub fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * a)
}

pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}
