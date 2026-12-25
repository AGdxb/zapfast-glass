//! The two pictures egui cannot draw: the moving ground of a scene, and the
//! message bubbles, flat as cut paper, with a chat's own tail and a soft
//! shadow. Both are one OpenGL paint callback each, like the panes in
//! [`crate::ui::liquid`].

use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, Pos2, Rect, Vec2, vec2};

/// Which side a bubble's tail is on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tail {
    #[default]
    None,
    Left,
    Right,
}

/// One bubble, in points; without a tail, any rounded shape.
#[derive(Clone, Copy, Debug)]
pub struct Bubble {
    pub center: Pos2,
    pub size: Vec2,
    pub radius: f32,
    pub color: Color32,
    pub tail: Tail,
    /// Clockwise, in radians.
    pub turn: f32,
    pub opacity: f32,
    /// How dark a shadow it casts, 0 to 1.
    pub shadow: f32,
}

impl Bubble {
    pub fn new(center: Pos2, size: Vec2, color: Color32) -> Self {
        Self {
            center,
            size,
            radius: size.min_elem() / 2.0,
            color,
            tail: Tail::None,
            turn: 0.0,
            opacity: 1.0,
            shadow: 0.35,
        }
    }
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }
    pub fn tail(mut self, tail: Tail) -> Self {
        self.tail = tail;
        self
    }
    pub fn turn(mut self, turn: f32) -> Self {
        self.turn = turn;
        self
    }
    pub fn shadow(mut self, shadow: f32) -> Self {
        self.shadow = shadow;
        self
    }

    /// Room around the shape for its shadow and tail.
    fn margin(&self) -> f32 {
        let small = self.size.min_elem();
        small * 0.45 + 4.0
    }
}

/// The ground of one scene: three tones of one colour.
pub type Tones = [Color32; 3];

/// A scene's ground, and the one it flows over while it arrives.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    pub tones: Tones,
    pub before: Tones,
    /// How far the new one has spread from `from`, 0 to 1.
    pub spread: f32,
    pub from: Pos2,
    pub time: f32,
    pub opacity: f32,
}

/// A paint callback that fills `rect` with `ground`.
pub fn ground(rect: Rect, ground: Ground) -> egui::Shape {
    callback(rect, move |painter, gl, info| {
        // SAFETY: called on the painting thread with its context current.
        unsafe { painter.ground(gl, info, rect, &ground) }
    })
}

/// A paint callback that draws `bubbles` in order over `screen`.
pub fn bubbles(screen: Rect, bubbles: Vec<Bubble>) -> egui::Shape {
    if bubbles.is_empty() {
        return egui::Shape::Noop;
    }
    callback(screen, move |painter, gl, info| {
        // SAFETY: as above.
        unsafe { painter.bubbles(gl, info, &bubbles) }
    })
}

fn callback(
    rect: Rect,
    paint: impl Fn(&Painter, &glow::Context, &egui::PaintCallbackInfo) + Send + Sync + 'static,
) -> egui::Shape {
    if !rect.is_positive() {
        return egui::Shape::Noop;
    }
    egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            for mut camera in STRUCK.lock().unwrap_or_else(|p| p.into_inner()).drain(..) {
                // SAFETY: called on the painting thread with its context current.
                unsafe { camera.strike(gl) };
            }
            let mut kept = PAINTER.lock().unwrap_or_else(|p| p.into_inner());
            // A window made anew has a context of its own.
            if kept
                .as_ref()
                .is_none_or(|(made_for, _)| !Arc::ptr_eq(made_for, gl))
            {
                // SAFETY: as above.
                *kept = Some((Arc::clone(gl), unsafe { Painter::new(gl) }));
            }
            if let Some((_, Some(kept))) = kept.as_ref() {
                paint(kept, gl, &info);
            }
        })),
    })
}

static PAINTER: Mutex<Option<(Arc<glow::Context>, Option<Painter>)>> = Mutex::new(None);

/// Cameras nobody films with any more. Only the painting thread can give them
/// back to the graphics card, so the next callback does.
static STRUCK: Mutex<Vec<super::video::Camera>> = Mutex::new(Vec::new());

/// Has `camera` given back.
pub(super) fn strike(camera: super::video::Camera) {
    let mut struck = STRUCK.lock().unwrap_or_else(|p| p.into_inner());
    struck.push(camera);
}

struct Painter {
    ground: Program<9>,
    bubble: Program<10>,
    vao: glow::VertexArray,
}

struct Program<const N: usize> {
    program: glow::Program,
    at: [Option<glow::UniformLocation>; N],
}

/// The quad `u_quad` (centre and half size, in clip space), or all of it.
const VERTEX: &str = r"
uniform vec4 u_quad;
out vec2 v_at;
void main() {
    vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1)) * 2.0 - 1.0;
    v_at = corner;
    gl_Position = vec4(u_quad.xy + corner * u_quad.zw, 0.0, 1.0);
}
";

const GROUND: &str = r"
uniform vec2 u_size;
uniform vec3 u_new[3];
uniform vec3 u_old[3];
uniform float u_spread;
uniform vec2 u_from;
uniform float u_time;
uniform float u_opacity;
uniform float u_pixel;
in vec2 v_at;
out vec4 o_color;

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

// Layered paper waves, each a shade of the scene's colour, slowly breathing.
vec3 waves(vec2 p, vec3 tone[3], float seed) {
    float t = u_time * 0.12 + seed;
    vec3 color = mix(tone[0], tone[1], smoothstep(-0.9, 1.1, p.y + p.x * 0.35) * 0.55);
    for (int i = 0; i < 3; i++) {
        float f = float(i);
        float edge = p.y + 0.62 - f * 0.40
            + 0.17 * sin(p.x * (1.5 + f * 0.35) + t * (1.0 + f * 0.4) + f * 2.1)
            + 0.07 * sin(p.x * (3.7 - f * 0.6) - t * 1.7 + f);
        float side = smoothstep(u_pixel * 1.5, -u_pixel * 1.5, edge);
        float shade = smoothstep(0.16, 0.0, edge) * (1.0 - side);
        vec3 layer = mix(tone[1], tone[2], (f + 1.0) / 3.0);
        color *= 1.0 - shade * 0.16;
        color = mix(color, layer, side * 0.85);
    }
    // Light from the top left.
    color += 0.07 * smoothstep(1.7, 0.0, length(p - vec2(-1.0, 1.0)));
    color *= 1.0 - 0.16 * smoothstep(0.9, 2.1, length(p));
    return color;
}

void main() {
    float aspect = u_size.x / u_size.y;
    vec2 p = v_at * vec2(aspect, 1.0);
    vec3 color = waves(p, u_new, 0.0);
    if (u_spread < 1.0) {
        vec2 d = p - u_from * vec2(aspect, 1.0);
        float angle = atan(d.y, d.x);
        float wobble = 0.09 * sin(angle * 5.0 + u_time * 4.0) + 0.05 * sin(angle * 9.0 - u_time * 6.0);
        float reach = u_spread * (length(vec2(aspect, 1.0)) * 2.0 + 0.4);
        float edge = length(d) - reach + wobble * min(reach, 1.0);
        vec3 before = waves(p, u_old, 7.0);
        // The rim of the liquid catches the light.
        float rim = smoothstep(0.05, 0.0, abs(edge + 0.03));
        color = mix(color + rim * 0.10, before, smoothstep(-u_pixel, u_pixel, edge));
    }
    color += (hash(gl_FragCoord.xy) - 0.5) * 0.022;
    o_color = vec4(color, 1.0) * u_opacity;
}
";

const BUBBLE: &str = r"
uniform vec2 u_reach;
uniform vec2 u_half;
uniform float u_radius;
uniform vec3 u_color;
uniform float u_tail;
uniform vec2 u_turn;
uniform float u_opacity;
uniform float u_shadow;
uniform float u_pixel;
in vec2 v_at;
out vec4 o_color;

// Distance to the outline, inside negative; y points down.
float outline(vec2 p) {
    vec2 q = abs(p) - u_half + u_radius;
    // Corners that ease into their sides, as a phone's do.
    vec2 c = max(q, 0.0);
    float corner = pow(pow(c.x, 2.4) + pow(c.y, 2.4), 1.0 / 2.4);
    float d = corner + min(max(q.x, q.y), 0.0) - u_radius;
    if (u_tail != 0.0) {
        // The lower part of the side again, straight down and then swinging
        // outwards to a point level with the bottom. It starts where the
        // bubble's own corner has not begun, so nothing shows where they meet.
        vec2 t = vec2(p.x * u_tail, p.y) - u_half;
        float r = min(u_radius, 0.62 * min(u_half.x, u_half.y));
        float swing = t.y < -0.75 * r ? t.x : 0.98 * r - length(t - vec2(0.98 * r, -0.75 * r));
        vec2 back = min(vec2(1.1 * u_radius), u_half);
        vec2 low = vec2(-back.x, -back.y);
        vec2 high = vec2(0.40 * r, 0.0);
        vec2 foot = abs(t - 0.5 * (low + high)) - 0.5 * (high - low);
        float block = length(max(foot, 0.0)) + min(max(foot.x, foot.y), 0.0);
        // The point is not sharp.
        float k = 0.10 * r;
        float h = clamp(0.5 - 0.5 * (block - swing) / k, 0.0, 1.0);
        float tail = mix(block, swing, h) + k * h * (1.0 - h);
        d = min(d, tail);
    }
    return d;
}

vec2 turned(vec2 at) {
    return vec2(at.x * u_turn.x + at.y * u_turn.y, -at.x * u_turn.y + at.y * u_turn.x);
}

void main() {
    vec2 at = v_at * u_reach;
    float d = outline(turned(at));
    float cover = smoothstep(u_pixel, -u_pixel, d);
    // One close shadow and one wide one, straight down.
    float small = min(min(u_half.x, u_half.y), 60.0);
    float near = max(outline(turned(at - vec2(0.0, small * 0.06))), 0.0) / (small * 0.12);
    float far = max(outline(turned(at - vec2(0.0, small * 0.22))) + small * 0.06, 0.0) / (small * 0.55);
    float fade = 1.0 - smoothstep(0.80, 1.0, max(abs(v_at.x), abs(v_at.y)));
    float shadow = u_shadow * (0.30 * exp(-near * near * 2.0) + 0.55 * exp(-far * far * 2.6)) * fade;
    // Matt, a breath lighter towards the top.
    float height = clamp(at.y / u_reach.y, -1.0, 1.0);
    vec3 color = mix(u_color, vec3(1.0), 0.07 * (0.5 - 0.5 * height));
    color *= 1.0 - 0.05 * (0.5 + 0.5 * height);
    float under = shadow * (1.0 - cover);
    // Premultiplied; the shadow is black.
    o_color = vec4(color * cover, cover + under) * u_opacity;
}
";

impl Painter {
    unsafe fn new(gl: &glow::Context) -> Option<Self> {
        let version = egui_glow::ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            log::info!("bubbles unavailable: {version:?} shaders");
            return None;
        }
        let header = match version {
            egui_glow::ShaderVersion::Es300 => "#version 300 es\nprecision highp float;\n",
            _ => version.version_declaration(),
        };
        // SAFETY: the caller's context is current on this thread.
        unsafe {
            Some(Self {
                ground: Program::new(
                    gl,
                    header,
                    GROUND,
                    [
                        "u_quad",
                        "u_size",
                        "u_new",
                        "u_old",
                        "u_spread",
                        "u_from",
                        "u_time",
                        "u_opacity",
                        "u_pixel",
                    ],
                )?,
                bubble: Program::new(
                    gl,
                    header,
                    BUBBLE,
                    [
                        "u_quad",
                        "u_reach",
                        "u_half",
                        "u_radius",
                        "u_color",
                        "u_tail",
                        "u_turn",
                        "u_opacity",
                        "u_shadow",
                        "u_pixel",
                    ],
                )?,
                vao: gl.create_vertex_array().ok()?,
            })
        }
    }

    /// Points everything at the callback's part of the window.
    unsafe fn begin(&self, gl: &glow::Context, info: &egui::PaintCallbackInfo) -> bool {
        let clip = info.clip_rect_in_pixels();
        let view = info.viewport_in_pixels();
        if clip.width_px <= 0 || clip.height_px <= 0 || view.width_px <= 0 || view.height_px <= 0 {
            return false;
        }
        // SAFETY: as in `new`.
        unsafe {
            gl.bind_vertex_array(Some(self.vao));
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.viewport(
                view.left_px,
                view.from_bottom_px,
                view.width_px,
                view.height_px,
            );
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(
                clip.left_px,
                clip.from_bottom_px,
                clip.width_px,
                clip.height_px,
            );
        }
        true
    }

    unsafe fn ground(
        &self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        rect: Rect,
        ground: &Ground,
    ) {
        let flat = |tones: &Tones| tones.map(rgb).concat();
        let from = (ground.from - rect.center()) / (rect.size() / 2.0);
        // SAFETY: as in `new`.
        unsafe {
            if !self.begin(gl, info) {
                return;
            }
            gl.use_program(Some(self.ground.program));
            let [quad, size, new, old, spread, start, time, opacity, pixel] = &self.ground.at;
            gl.uniform_4_f32(quad.as_ref(), 0.0, 0.0, 1.0, 1.0);
            gl.uniform_2_f32(size.as_ref(), rect.width(), rect.height());
            gl.uniform_3_f32_slice(new.as_ref(), &flat(&ground.tones));
            gl.uniform_3_f32_slice(old.as_ref(), &flat(&ground.before));
            gl.uniform_1_f32(spread.as_ref(), ground.spread);
            gl.uniform_2_f32(start.as_ref(), from.x, -from.y);
            gl.uniform_1_f32(time.as_ref(), ground.time);
            gl.uniform_1_f32(opacity.as_ref(), ground.opacity);
            gl.uniform_1_f32(
                pixel.as_ref(),
                2.0 / (rect.height() * info.pixels_per_point),
            );
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_vertex_array(None);
        }
    }

    unsafe fn bubbles(
        &self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        bubbles: &[Bubble],
    ) {
        let view = info.viewport;
        // SAFETY: as in `new`.
        unsafe {
            if !self.begin(gl, info) {
                return;
            }
            gl.use_program(Some(self.bubble.program));
            let [
                quad,
                reach,
                half,
                radius,
                color,
                tail,
                turn,
                opacity,
                shadow,
                pixel,
            ] = &self.bubble.at;
            gl.uniform_1_f32(pixel.as_ref(), 0.75 / info.pixels_per_point);
            for bubble in bubbles {
                if bubble.opacity <= 0.0 || bubble.size.min_elem() < 0.5 {
                    continue;
                }
                let (sin, cos) = bubble.turn.sin_cos();
                let size = bubble.size / 2.0;
                let turned = vec2(
                    size.x * cos.abs() + size.y * sin.abs(),
                    size.x * sin.abs() + size.y * cos.abs(),
                ) + Vec2::splat(bubble.margin());
                if !Rect::from_center_size(bubble.center, turned * 2.0).intersects(view) {
                    continue;
                }
                let at = (bubble.center - view.center()) / (view.size() / 2.0);
                // Clip space points up; the shader's own space points down.
                gl.uniform_4_f32(
                    quad.as_ref(),
                    at.x,
                    -at.y,
                    turned.x * 2.0 / view.width(),
                    -turned.y * 2.0 / view.height(),
                );
                gl.uniform_2_f32(reach.as_ref(), turned.x, turned.y);
                gl.uniform_2_f32(half.as_ref(), size.x, size.y);
                gl.uniform_1_f32(radius.as_ref(), bubble.radius.min(size.min_elem()));
                let [r, g, b] = rgb(bubble.color);
                gl.uniform_3_f32(color.as_ref(), r, g, b);
                gl.uniform_1_f32(
                    tail.as_ref(),
                    match bubble.tail {
                        Tail::None => 0.0,
                        Tail::Left => -1.0,
                        Tail::Right => 1.0,
                    },
                );
                gl.uniform_2_f32(turn.as_ref(), cos, sin);
                gl.uniform_1_f32(opacity.as_ref(), bubble.opacity);
                gl.uniform_1_f32(shadow.as_ref(), bubble.shadow);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            gl.bind_vertex_array(None);
        }
    }
}

fn rgb(color: Color32) -> [f32; 3] {
    let [r, g, b, _] = color.to_normalized_gamma_f32();
    [r, g, b]
}

impl<const N: usize> Program<N> {
    /// Compiles and links, or says why not and gives nothing.
    unsafe fn new(
        gl: &glow::Context,
        header: &str,
        fragment: &str,
        uniforms: [&str; N],
    ) -> Option<Self> {
        // SAFETY: the caller's context is current on this thread.
        unsafe {
            let program = gl.create_program().ok()?;
            let mut parts = Vec::new();
            for (kind, source) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, fragment),
            ] {
                let shader = gl.create_shader(kind).ok()?;
                gl.shader_source(shader, &format!("{header}{source}"));
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    log::warn!("a Wrapped shader: {}", gl.get_shader_info_log(shader));
                    return None;
                }
                gl.attach_shader(program, shader);
                parts.push(shader);
            }
            gl.link_program(program);
            for shader in parts {
                gl.detach_shader(program, shader);
                gl.delete_shader(shader);
            }
            if !gl.get_program_link_status(program) {
                log::warn!("a Wrapped program: {}", gl.get_program_info_log(program));
                return None;
            }
            Some(Self {
                program,
                at: uniforms.map(|name| gl.get_uniform_location(program, name)),
            })
        }
    }
}
