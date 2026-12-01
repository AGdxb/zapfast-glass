//! Custom: Liquid Glass. A floating control is a lens over whatever egui has
//! already drawn beneath it: the picture under it is copied, blurred, bent
//! inwards along the rim as a thick pane bends it, tinted, and lit along its
//! edge from the top left. egui has none of this, so it is an OpenGL paint
//! callback that runs just before the control's own content is drawn.
//!
//! The lens only ever lies under ordinary egui shapes: where the context
//! cannot run it, the tint its caller paints over it is all that shows, and
//! [`available`] says so, for a caller that would then rather paint more of
//! that tint.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Color32, Rect};

/// One pane of glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    /// Where the pane lies.
    pub rect: Rect,
    /// Its corner radius, in points. Half its height makes a capsule.
    pub radius: f32,
    /// The film over what shows through, premultiplied: its alpha is how
    /// much of the picture beneath it covers.
    pub tint: Color32,
    /// How much of what shows through is the blurred copy, 0 to 1.
    pub frost: f32,
    /// How far the rim bends the picture inwards, in points.
    pub bend: f32,
    /// How wide the bending rim is, in points.
    pub bezel: f32,
    /// How bright the lit edge is, 0 to 1.
    pub rim: f32,
    /// The colour of that edge's light: white, or the accent around a
    /// field that has the keyboard.
    pub edge: Color32,
    /// Light the pane gathers while it is hovered or pressed, 0 to 1.
    pub glow: f32,
    /// How much brightness beneath the pane is taken away, 0 to 1: a dark
    /// pane dims a bright picture under it so text on it stays readable.
    pub shade: f32,
    /// Whether the pane sits in a dark interface.
    pub dark: bool,
    /// 0 fades the pane out.
    pub opacity: f32,
    /// Whether it shows what is beneath it. Without, it is only its film
    /// and its lit edge: for glass over the window's own material.
    pub backdrop: bool,
}

impl Lens {
    /// The pane a control floats on over a conversation in `palette`: a
    /// film light enough to show what scrolls beneath it, bent along a rim
    /// as wide as the pane is round.
    pub fn floating(palette: &crate::theme::Palette, rect: Rect, radius: f32) -> Self {
        let rim = radius.min(rect.height() / 2.0).clamp(6.0, 16.0);
        Self {
            rect,
            radius,
            tint: if palette.dark {
                Color32::from_white_alpha(DARK_FILM)
            } else {
                Color32::from_white_alpha(LIGHT_FILM)
            },
            frost: 1.0,
            bend: rim * 1.15,
            bezel: rim,
            rim: 1.0,
            edge: Color32::WHITE,
            glow: 0.0,
            shade: if palette.dark { 0.5 } else { 0.0 },
            dark: palette.dark,
            opacity: 1.0,
            backdrop: true,
        }
    }

    /// The same pane, fainter or brighter under the pointer.
    pub fn glowing(self, glow: f32) -> Self {
        Self { glow, ..self }
    }

    /// The same pane, faded.
    pub fn faded(self, opacity: f32) -> Self {
        Self {
            opacity: self.opacity * opacity,
            ..self
        }
    }

    /// The same pane, its edge lit in `color` by `amount`, 0 to 1, of the
    /// way from white: a field that holds the keyboard.
    pub fn lit(self, color: Color32, amount: f32) -> Self {
        Self {
            edge: Color32::WHITE.lerp_to_gamma(color, amount.clamp(0.0, 1.0)),
            glow: self.glow + 0.25 * amount,
            ..self
        }
    }
}

/// How much white a dark pane lays over what shows through it: enough to
/// lift it off a near-black chat.
const DARK_FILM: u8 = 20;
/// How much white a light pane lays over what shows through it.
const LIGHT_FILM: u8 = 150;

/// Glass floating over a conversation: its soft shadow and the pane. Where
/// the lens cannot be drawn, the flat tinted pill the theme had before it.
pub fn glass(palette: &crate::theme::Palette, rect: Rect, radius: f32) -> egui::Shape {
    glass_with(palette, Lens::floating(palette, rect, radius))
}

/// [`glass`] for a pane of the caller's own.
pub fn glass_with(palette: &crate::theme::Palette, lens: Lens) -> egui::Shape {
    let radius = egui::CornerRadius::from(lens.radius.min(lens.rect.height() / 2.0));
    if !available() {
        return egui::Shape::Vec(vec![
            egui::Shape::rect_filled(
                lens.rect,
                radius,
                palette.glass().gamma_multiply(lens.opacity),
            ),
            egui::Shape::rect_stroke(
                lens.rect,
                radius,
                egui::Stroke::new(1.0, palette.glass_edge().color.gamma_multiply(lens.opacity)),
                egui::StrokeKind::Inside,
            ),
        ]);
    }
    let shadow = egui::epaint::Shadow {
        offset: [0, 3],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(if palette.dark { 70 } else { 28 })
            .gamma_multiply(lens.opacity),
    };
    egui::Shape::Vec(vec![shadow.as_shape(lens.rect, radius).into(), shape(lens)])
}

/// Lays a pane of glass under every surface that floats over the window for
/// a moment and is filled with the palette's [`floating_fill`]: menus,
/// pop-ups, toasts, tooltips. Each is an egui frame painted by code that
/// knows nothing of the lens, so this runs once at the end of the interface,
/// finds those frames among what the layers above the window's own have
/// painted, by their fill, and puts the lens beneath each: what the surface
/// covers shows through it blurred and bent, under the frame's own film.
///
/// [`floating_fill`]: crate::theme::Palette::floating_fill
pub fn under_surfaces(ctx: &egui::Context, palette: &crate::theme::Palette) {
    if !palette.vibrant() || !available() {
        return;
    }
    let film = palette.floating_fill();
    let layers: Vec<egui::LayerId> = ctx.memory(|memory| {
        memory
            .layer_ids()
            .filter(|layer| layer.order != egui::Order::Background)
            .collect()
    });
    let (now, pointer) = ctx.input(|input| (input.time, input.pointer.latest_pos()));
    let pass = ctx.cumulative_pass_nr();
    let moves = crate::motion::plays(ctx);
    let pops_id = egui::Id::new("liquid-surface-pops");
    let mut pops = ctx
        .data(|data| data.get_temp::<Pops>(pops_id))
        .unwrap_or_default();
    let mut popping = false;
    ctx.graphics_mut(|graphics| {
        for layer in layers {
            let Some(list) = graphics.get_mut(layer) else {
                continue;
            };
            let found: Vec<(usize, Rect, f32, f32)> = list
                .all_entries()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let (rect, radius, opacity) = filmed(&entry.shape, film)?;
                    Some((index, rect, radius, opacity))
                })
                .collect();
            let Some(&(_, first, ..)) = found.first() else {
                continue;
            };
            // A surface that was not there in the last pass has just opened:
            // it grows out of the point nearest the pointer, a little past
            // its size and back.
            let pop = pops
                .0
                .entry(layer)
                .or_insert((f64::NEG_INFINITY, 0, first.center()));
            if pop.1 + 1 < pass && moves {
                *pop = (
                    now,
                    pass,
                    pointer.map_or(first.center(), |at| first.clamp(at)),
                );
            }
            pop.1 = pass;
            let age = (now - pop.0) as f32;
            for (index, rect, radius, opacity) in found {
                let lens = surface(palette, rect, radius).faded(opacity);
                list.mutate_shape(egui::layers::ShapeIdx(index), |entry| {
                    let frame = std::mem::replace(&mut entry.shape, egui::Shape::Noop);
                    entry.shape = egui::Shape::Vec(vec![shape(lens), frame]);
                });
            }
            // The pane grows with its surface: its callback's rectangle is
            // scaled with the rest, and it is drawn where that lands.
            if age < POP_SECONDS {
                popping = true;
                let scale = 1.0 - POP_SHRINK * (1.0 - spring(age));
                list.transform(egui::emath::TSTransform::new(
                    pop.2.to_vec2() * (1.0 - scale),
                    scale,
                ));
            }
        }
    });
    // Surfaces gone for a while are forgotten; one that returns opens anew.
    pops.0.retain(|_, pop| pop.1 + 1 >= pass);
    ctx.data_mut(|data| data.insert_temp(pops_id, pops));
    if popping {
        ctx.request_repaint();
    }
}

/// When each floating surface's layer opened, the last pass it was seen in,
/// and the point it grows from.
#[derive(Clone, Default)]
struct Pops(std::collections::HashMap<egui::LayerId, (f64, u64, egui::Pos2)>);

/// How long a surface takes to open.
const POP_SECONDS: f32 = 0.32;
/// How much smaller than itself it starts.
const POP_SHRINK: f32 = 0.08;

/// How far a surface has opened after `seconds`: quickly, a little past its
/// size, and back.
fn spring(seconds: f32) -> f32 {
    super::widgets::spring(seconds, 30.0, 0.62)
}

/// The pane under a surface that floats for a moment: it adds no film of
/// its own, the surface's fill being that.
fn surface(palette: &crate::theme::Palette, rect: Rect, radius: f32) -> Lens {
    Lens {
        tint: Color32::TRANSPARENT,
        bend: 10.0,
        bezel: 12.0,
        rim: 0.9,
        ..Lens::floating(palette, rect, radius)
    }
}

/// Where `shape` paints a frame filled with `film`, how round it is, and how
/// faded: a frame fading in or out paints the same colour, thinner.
fn filmed(shape: &egui::Shape, film: Color32) -> Option<(Rect, f32, f32)> {
    match shape {
        egui::Shape::Rect(rect) => {
            let opacity = faded_from(rect.fill, film)?;
            Some((rect.rect, f32::from(rect.corner_radius.nw), opacity))
        }
        egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| filmed(shape, film)),
        _ => None,
    }
}

/// How faded `color` is from `film`, if it is that colour at all: every
/// channel the same share of it, within rounding.
fn faded_from(color: Color32, film: Color32) -> Option<f32> {
    if film.a() == 0 || color.a() < 8 {
        return None;
    }
    let share = f32::from(color.a()) / f32::from(film.a());
    if share > 1.02 {
        return None;
    }
    let close = |faded: u8, full: u8| (f32::from(faded) - f32::from(full) * share).abs() <= 2.0;
    (close(color.r(), film.r()) && close(color.g(), film.g()) && close(color.b(), film.b()))
        .then_some(share.min(1.0))
}

/// Whether the lens can be drawn here, as far as is known: true until a
/// context has refused its shaders.
pub fn available() -> bool {
    !UNAVAILABLE.load(Ordering::Relaxed)
}

static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// Room around the pane for its antialiased edge, in points.
const MARGIN: f32 = 1.0;

/// A paint callback that draws `lens` over what is already painted.
pub fn shape(lens: Lens) -> egui::Shape {
    if !lens.rect.is_positive() || lens.opacity <= 0.0 {
        return egui::Shape::Noop;
    }
    egui::Shape::Callback(egui::PaintCallback {
        rect: lens.rect.expand(MARGIN),
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            let mut liquid = LIQUID.lock().unwrap_or_else(|p| p.into_inner());
            // A window made anew has a new context; the old one took its
            // objects with it. A context that cannot bend light is asked once.
            if liquid
                .as_ref()
                .is_none_or(|(made_for, _)| !Arc::ptr_eq(made_for, gl))
            {
                // SAFETY: called on the painting thread with its context current.
                let made = unsafe { Liquid::new(gl) };
                UNAVAILABLE.store(made.is_none(), Ordering::Relaxed);
                *liquid = Some((Arc::clone(gl), made));
            }
            if let Some((_, Some(liquid))) = liquid.as_mut() {
                // SAFETY: as above.
                unsafe { liquid.paint(gl, &info, &lens) };
            }
        })),
    })
}

/// The objects for the current context, kept with it, or nothing where it
/// cannot run them.
static LIQUID: Mutex<Option<(Arc<glow::Context>, Option<Liquid>)>> = Mutex::new(None);

/// A full-size copy of what lies under the pane, smaller ones to blur, and
/// the two programs.
struct Liquid {
    blur: glow::Program,
    blur_at: BlurUniforms,
    lens: glow::Program,
    lens_at: LensUniforms,
    vao: glow::VertexArray,
    sharp: Target,
    half: Target,
    quarter: [Target; 2],
}

struct BlurUniforms {
    texture: Option<glow::UniformLocation>,
    step: Option<glow::UniformLocation>,
    scale: Option<glow::UniformLocation>,
    limit: Option<glow::UniformLocation>,
}

struct LensUniforms {
    sharp: Option<glow::UniformLocation>,
    blurred: Option<glow::UniformLocation>,
    size: Option<glow::UniformLocation>,
    center: Option<glow::UniformLocation>,
    half: Option<glow::UniformLocation>,
    radius: Option<glow::UniformLocation>,
    bezel: Option<glow::UniformLocation>,
    bend: Option<glow::UniformLocation>,
    frost: Option<glow::UniformLocation>,
    tint: Option<glow::UniformLocation>,
    rim: Option<glow::UniformLocation>,
    edge: Option<glow::UniformLocation>,
    glow: Option<glow::UniformLocation>,
    shade: Option<glow::UniformLocation>,
    dark: Option<glow::UniformLocation>,
    opacity: Option<glow::UniformLocation>,
    pixel: Option<glow::UniformLocation>,
    backdrop: Option<glow::UniformLocation>,
    sharp_texel: Option<glow::UniformLocation>,
    blur_scale: Option<glow::UniformLocation>,
    blur_limit: Option<glow::UniformLocation>,
}

/// A texture that only ever grows, and its framebuffer. A frame draws many
/// panes of many sizes; each uses the corner of the texture it needs.
struct Target {
    texture: glow::Texture,
    framebuffer: glow::Framebuffer,
    size: (i32, i32),
}

const VERTEX: &str = r"
out vec2 v_uv;
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

/// Nine taps folded into five linear samples, kept within the corner of the
/// texture that holds this pane.
const BLUR: &str = r"
uniform sampler2D u_texture;
uniform vec2 u_step;
uniform vec2 u_scale;
uniform vec2 u_limit;
in vec2 v_uv;
out vec4 o_color;
vec4 tap(vec2 uv) {
    return texture(u_texture, clamp(uv, vec2(0.0), u_limit));
}
void main() {
    vec2 uv = v_uv * u_scale;
    vec2 near = u_step * 1.3846153846;
    vec2 far = u_step * 3.2307692308;
    o_color = tap(uv) * 0.2270270270
        + (tap(uv + near) + tap(uv - near)) * 0.3162162162
        + (tap(uv + far) + tap(uv - far)) * 0.0702702703;
}
";

/// The pane itself. Everything is in pixels from the copied region's bottom
/// left corner, as OpenGL counts them.
const LENS: &str = r"
uniform sampler2D u_sharp;
uniform sampler2D u_blur;
uniform vec2 u_size;
uniform vec2 u_center;
uniform vec2 u_half;
uniform float u_radius;
uniform float u_bezel;
uniform float u_bend;
uniform float u_frost;
uniform vec4 u_tint;
uniform float u_rim;
uniform vec3 u_edge;
uniform float u_glow;
uniform float u_shade;
uniform float u_dark;
uniform float u_opacity;
uniform float u_pixel;
uniform float u_backdrop;
uniform vec2 u_sharp_texel;
uniform vec2 u_blur_scale;
uniform vec2 u_blur_limit;
in vec2 v_uv;
out vec4 o_color;

// Distance to the pane's edge: negative inside it.
float edge(vec2 p) {
    vec2 q = abs(p) - u_half + u_radius;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - u_radius;
}

vec4 sharp_at(vec2 p) {
    return texture(u_sharp, clamp(p, vec2(0.5), u_size - 0.5) * u_sharp_texel);
}

vec4 blur_at(vec2 p) {
    return texture(u_blur, clamp(p / u_size * u_blur_scale, vec2(0.0), u_blur_limit));
}

vec4 seen(vec2 p) {
    return mix(sharp_at(p), blur_at(p), u_frost);
}

void main() {
    vec2 p = v_uv * u_size;
    vec2 local = p - u_center;
    float d = edge(local);
    float cover = (1.0 - smoothstep(-0.75, 0.75, d)) * u_opacity;
    if (cover <= 0.002) {
        discard;
    }
    vec2 e = vec2(1.0, 0.0);
    vec2 n = vec2(edge(local + e.xy) - edge(local - e.xy), edge(local + e.yx) - edge(local - e.yx));
    n /= max(length(n), 0.0001);
    float depth = max(-d, 0.0);
    // 1 at the edge, 0 where the rim ends and the pane lies flat.
    float k = 1.0 - clamp(depth / max(u_bezel, 1.0), 0.0, 1.0);
    vec4 glass = u_tint;
    if (u_backdrop > 0.5) {
        // A thick pane's rounded edge bends what is under it towards its
        // middle, most at the very edge, and each colour a little apart.
        vec2 shift = -n * u_bend * k * k * k;
        vec4 base = seen(p + shift);
        base.r = seen(p + shift * 1.14).r;
        base.b = seen(p + shift * 0.86).b;
        // Glass gathers the colours behind it, and a dark pane takes the
        // glare off a bright picture so what is written on it stays clear.
        float luma = dot(base.rgb, vec3(0.2126, 0.7152, 0.0722));
        base.rgb = mix(vec3(luma), base.rgb, 1.0 + 0.4 * u_frost);
        base.rgb *= 1.0 - u_shade * smoothstep(0.12, 0.85, luma);
        base.rgb = clamp(base.rgb, vec3(0.0), vec3(base.a));
        glass = base * (1.0 - u_tint.a) + u_tint;
    }
    // Lit from the top left: a bright line along the edge that faces the
    // light, a fainter one where it leaves through the far edge, and a glow
    // caught in the rim between.
    vec2 light = normalize(vec2(-0.5, 0.86));
    float facing = dot(n, light);
    float line = 1.0 - smoothstep(0.0, 1.5 * u_pixel, depth);
    float lit = 0.2 + 0.8 * pow(max(facing, 0.0), 1.3) + 0.55 * pow(max(-facing, 0.0), 2.4);
    float caught = k * k * (0.03 + 0.09 * max(facing, 0.0) + 0.05 * max(-facing, 0.0));
    float shine = (line * lit * 0.6 + caught) * u_rim + u_glow * (0.05 + 0.1 * k * k);
    // On a light pane a white edge alone would not show: a hairline of
    // shadow sits just inside it.
    float hairline = line * (1.0 - u_dark) * 0.1 * u_rim;
    glass.rgb = glass.rgb * (1.0 - hairline) + u_edge * shine;
    glass.a = clamp(glass.a + shine, 0.0, 1.0);
    glass.rgb = min(glass.rgb, vec3(glass.a));
    if (u_backdrop > 0.5) {
        o_color = mix(sharp_at(p), glass, cover);
    } else {
        o_color = glass * cover;
    }
}
";

impl Liquid {
    /// The programs and an empty vertex array, or nothing where the context
    /// cannot run them; the panes then go without the lens.
    unsafe fn new(gl: &glow::Context) -> Option<Self> {
        let version = egui_glow::ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            log::info!("liquid glass unavailable: {version:?} shaders");
            return None;
        }
        let header = match version {
            egui_glow::ShaderVersion::Es300 => "#version 300 es\nprecision highp float;\n",
            _ => version.version_declaration(),
        };
        // SAFETY: the caller's context is current on this thread.
        unsafe {
            let blur = program(gl, header, BLUR)?;
            let lens = program(gl, header, LENS)?;
            let at = |program, name| gl.get_uniform_location(program, name);
            Some(Self {
                blur_at: BlurUniforms {
                    texture: at(blur, "u_texture"),
                    step: at(blur, "u_step"),
                    scale: at(blur, "u_scale"),
                    limit: at(blur, "u_limit"),
                },
                lens_at: LensUniforms {
                    sharp: at(lens, "u_sharp"),
                    blurred: at(lens, "u_blur"),
                    size: at(lens, "u_size"),
                    center: at(lens, "u_center"),
                    half: at(lens, "u_half"),
                    radius: at(lens, "u_radius"),
                    bezel: at(lens, "u_bezel"),
                    bend: at(lens, "u_bend"),
                    frost: at(lens, "u_frost"),
                    tint: at(lens, "u_tint"),
                    rim: at(lens, "u_rim"),
                    edge: at(lens, "u_edge"),
                    glow: at(lens, "u_glow"),
                    shade: at(lens, "u_shade"),
                    dark: at(lens, "u_dark"),
                    opacity: at(lens, "u_opacity"),
                    pixel: at(lens, "u_pixel"),
                    backdrop: at(lens, "u_backdrop"),
                    sharp_texel: at(lens, "u_sharp_texel"),
                    blur_scale: at(lens, "u_blur_scale"),
                    blur_limit: at(lens, "u_blur_limit"),
                },
                blur,
                lens,
                vao: gl.create_vertex_array().ok()?,
                sharp: Target::new(gl)?,
                half: Target::new(gl)?,
                quarter: [Target::new(gl)?, Target::new(gl)?],
            })
        }
    }

    /// Draws `lens` over the region of the bound framebuffer under `info`.
    unsafe fn paint(&mut self, gl: &glow::Context, info: &egui::PaintCallbackInfo, lens: &Lens) {
        let region = info.viewport_in_pixels();
        let clip = info.clip_rect_in_pixels();
        let (x, y, w, h) = (
            region.left_px,
            region.from_bottom_px,
            region.width_px,
            region.height_px,
        );
        if w <= 0 || h <= 0 || clip.width_px <= 0 || clip.height_px <= 0 {
            return;
        }
        // Whatever moved or scaled the layer this pane was painted in (a
        // sliding view, a menu growing open) moved the callback's rectangle
        // with it: the pane is drawn where that rectangle now is, at its
        // scale.
        let grown = info.viewport.width() / (lens.rect.width() + 2.0 * MARGIN);
        let middle = info.viewport.center();
        let scale = info.pixels_per_point * grown;
        let screen_height = info.screen_size_px[1] as f32;
        // The pane's middle from the region's bottom left corner. The region
        // is clamped to the window; the pane may reach past it.
        let center = (
            middle.x * info.pixels_per_point - x as f32,
            screen_height - middle.y * info.pixels_per_point - y as f32,
        );
        let half = (
            lens.rect.width() * scale / 2.0,
            lens.rect.height() * scale / 2.0,
        );
        let inradius = half.0.min(half.1);
        let radius = (lens.radius * scale).min(inradius);
        // The rim never reaches past the pane's middle, where its two sides
        // would bend the picture apart.
        let bezel = (lens.bezel * scale).min(inradius);
        // SAFETY: the caller's context is current on this thread, and every
        // object used here was made for it.
        unsafe {
            let screen = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            gl.bind_vertex_array(Some(self.vao));
            let mut blur_scale = (1.0, 1.0);
            let mut blur_limit = (1.0, 1.0);
            if lens.backdrop {
                let halved = ((w + 1) / 2, (h + 1) / 2);
                let small = ((halved.0 + 1) / 2, (halved.1 + 1) / 2);
                self.sharp.reserve(gl, (w, h));
                self.half.reserve(gl, halved);
                for target in &mut self.quarter {
                    target.reserve(gl, small);
                }
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                // What is under the pane, then two halvings of it to blur.
                let copies = [
                    (screen, (x, y, w, h), &self.sharp, (w, h), glow::NEAREST),
                    (
                        Some(self.sharp.framebuffer),
                        (0, 0, w, h),
                        &self.half,
                        halved,
                        glow::LINEAR,
                    ),
                    (
                        Some(self.half.framebuffer),
                        (0, 0, halved.0, halved.1),
                        &self.quarter[0],
                        small,
                        glow::LINEAR,
                    ),
                ];
                for (from, (fx, fy, fw, fh), to, (tw, th), filter) in copies {
                    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, from);
                    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(to.framebuffer));
                    gl.blit_framebuffer(
                        fx,
                        fy,
                        fx + fw,
                        fy + fh,
                        0,
                        0,
                        tw,
                        th,
                        glow::COLOR_BUFFER_BIT,
                        filter,
                    );
                }
                let texture = self.quarter[0].size;
                blur_scale = (
                    small.0 as f32 / texture.0 as f32,
                    small.1 as f32 / texture.1 as f32,
                );
                blur_limit = (
                    (small.0 as f32 - 0.5) / texture.0 as f32,
                    (small.1 as f32 - 0.5) / texture.1 as f32,
                );
                gl.use_program(Some(self.blur));
                gl.active_texture(glow::TEXTURE0);
                gl.uniform_1_i32(self.blur_at.texture.as_ref(), 0);
                gl.uniform_2_f32(self.blur_at.scale.as_ref(), blur_scale.0, blur_scale.1);
                gl.uniform_2_f32(self.blur_at.limit.as_ref(), blur_limit.0, blur_limit.1);
                gl.viewport(0, 0, small.0, small.1);
                // Two rounds, the second reaching twice as far.
                for spread in [1.0, 2.0] {
                    for (from, to, direction) in [(0, 1, (1.0, 0.0)), (1, 0, (0.0, 1.0))] {
                        gl.bind_framebuffer(
                            glow::DRAW_FRAMEBUFFER,
                            Some(self.quarter[to].framebuffer),
                        );
                        gl.bind_texture(glow::TEXTURE_2D, Some(self.quarter[from].texture));
                        gl.uniform_2_f32(
                            self.blur_at.step.as_ref(),
                            direction.0 * spread / texture.0 as f32,
                            direction.1 * spread / texture.1 as f32,
                        );
                        gl.draw_arrays(glow::TRIANGLES, 0, 3);
                    }
                }
                // The pane replaces what it copied.
                gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
            } else {
                gl.enable(glow::BLEND);
            }
            gl.viewport(x, y, w, h);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(
                clip.left_px,
                clip.from_bottom_px,
                clip.width_px,
                clip.height_px,
            );
            gl.use_program(Some(self.lens));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.sharp.texture));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.quarter[0].texture));
            let at = &self.lens_at;
            let [r, g, b, a] = lens.tint.to_normalized_gamma_f32();
            gl.uniform_1_i32(at.sharp.as_ref(), 0);
            gl.uniform_1_i32(at.blurred.as_ref(), 1);
            gl.uniform_2_f32(at.size.as_ref(), w as f32, h as f32);
            gl.uniform_2_f32(at.center.as_ref(), center.0, center.1);
            gl.uniform_2_f32(at.half.as_ref(), half.0, half.1);
            gl.uniform_1_f32(at.radius.as_ref(), radius);
            gl.uniform_1_f32(at.bezel.as_ref(), bezel);
            gl.uniform_1_f32(at.bend.as_ref(), lens.bend * scale);
            gl.uniform_1_f32(at.frost.as_ref(), lens.frost.clamp(0.0, 1.0));
            gl.uniform_4_f32(at.tint.as_ref(), r, g, b, a);
            gl.uniform_1_f32(at.rim.as_ref(), lens.rim);
            let [edge_r, edge_g, edge_b, _] = lens.edge.to_normalized_gamma_f32();
            gl.uniform_3_f32(at.edge.as_ref(), edge_r, edge_g, edge_b);
            gl.uniform_1_f32(at.glow.as_ref(), lens.glow);
            gl.uniform_1_f32(at.shade.as_ref(), lens.shade);
            gl.uniform_1_f32(at.dark.as_ref(), if lens.dark { 1.0 } else { 0.0 });
            gl.uniform_1_f32(at.opacity.as_ref(), lens.opacity.clamp(0.0, 1.0));
            gl.uniform_1_f32(at.pixel.as_ref(), info.pixels_per_point);
            gl.uniform_1_f32(at.backdrop.as_ref(), if lens.backdrop { 1.0 } else { 0.0 });
            gl.uniform_2_f32(
                at.sharp_texel.as_ref(),
                1.0 / self.sharp.size.0.max(1) as f32,
                1.0 / self.sharp.size.1.max(1) as f32,
            );
            gl.uniform_2_f32(at.blur_scale.as_ref(), blur_scale.0, blur_scale.1);
            gl.uniform_2_f32(at.blur_limit.as_ref(), blur_limit.0, blur_limit.1);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            // egui restores the rest of its state after a callback.
        }
    }
}

impl Target {
    unsafe fn new(gl: &glow::Context) -> Option<Self> {
        // SAFETY: the caller's context is current on this thread.
        unsafe {
            let texture = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (parameter, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, parameter, value as i32);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            let framebuffer = gl.create_framebuffer().ok()?;
            Some(Self {
                texture,
                framebuffer,
                size: (0, 0),
            })
        }
    }

    /// Makes the texture at least `size` pixels, in steps, so that panes of
    /// slightly different sizes do not each allocate it again.
    unsafe fn reserve(&mut self, gl: &glow::Context, size: (i32, i32)) {
        if self.size.0 >= size.0 && self.size.1 >= size.1 {
            return;
        }
        let grown = |have: i32, need: i32| have.max((need + 63) / 64 * 64);
        self.size = (grown(self.size.0, size.0), grown(self.size.1, size.1));
        // SAFETY: the caller's context is current on this thread.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                self.size.0,
                self.size.1,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.framebuffer));
            gl.framebuffer_texture_2d(
                glow::DRAW_FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(self.texture),
                0,
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }
}

/// Compiles and links the shared vertex shader with `fragment`.
unsafe fn program(gl: &glow::Context, header: &str, fragment: &str) -> Option<glow::Program> {
    // SAFETY: the caller's context is current on this thread.
    unsafe {
        let program = gl.create_program().ok()?;
        let mut shaders = Vec::new();
        for (kind, source) in [
            (glow::VERTEX_SHADER, VERTEX),
            (glow::FRAGMENT_SHADER, fragment),
        ] {
            let shader = gl.create_shader(kind).ok()?;
            gl.shader_source(shader, &format!("{header}{source}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                log::warn!("liquid glass shader: {}", gl.get_shader_info_log(shader));
                return None;
            }
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.link_program(program);
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        if !gl.get_program_link_status(program) {
            log::warn!("liquid glass program: {}", gl.get_program_info_log(program));
            return None;
        }
        Some(program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lens(rect: Rect) -> Lens {
        Lens {
            rect,
            radius: 12.0,
            tint: Color32::from_white_alpha(20),
            frost: 1.0,
            bend: 10.0,
            bezel: 12.0,
            rim: 1.0,
            edge: Color32::WHITE,
            glow: 0.0,
            shade: 0.4,
            dark: true,
            opacity: 1.0,
            backdrop: true,
        }
    }

    /// A pane with nothing to show paints nothing, and one that shows is a
    /// callback with room for its antialiased edge.
    #[test]
    fn a_pane_is_a_callback_over_its_rect_or_nothing() {
        let rect = Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(120.0, 40.0));
        let egui::Shape::Callback(callback) = shape(lens(rect)) else {
            panic!("a visible pane is a paint callback");
        };
        assert_eq!(callback.rect, rect.expand(MARGIN));
        assert!(matches!(shape(lens(Rect::NOTHING)), egui::Shape::Noop));
        let faded = Lens {
            opacity: 0.0,
            ..lens(rect)
        };
        assert!(matches!(shape(faded), egui::Shape::Noop));
        assert!(available());
    }

    /// A surface is found by its film, at any strength of a fade, and no
    /// other colour is taken for it.
    #[test]
    fn a_floating_surface_is_known_by_its_film() {
        let palette = crate::theme::Palette::messages();
        let film = palette.floating_fill();
        let rect = Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(200.0, 120.0));
        let frame = |fill: Color32| {
            egui::Shape::Vec(vec![
                egui::Shape::Noop,
                egui::Shape::rect_filled(rect, 12.0, fill),
            ])
        };
        let (found, radius, opacity) = filmed(&frame(film), film).expect("the film");
        assert_eq!((found, radius), (rect, 12.0));
        assert!((opacity - 1.0).abs() < 0.01);
        let (.., opacity) = filmed(&frame(film.gamma_multiply(0.5)), film).expect("fading");
        assert!((opacity - 0.5).abs() < 0.03, "{opacity}");
        for other in [
            palette.overlay,
            palette.panel,
            palette.tint(0.1),
            Color32::from_black_alpha(120),
            Color32::TRANSPARENT,
        ] {
            assert!(filmed(&frame(other), film).is_none(), "{other:?}");
        }
    }

    /// Menus and toasts get their pane at the end of the frame, beneath the
    /// frame that knew nothing of it.
    #[test]
    fn a_menu_frame_gets_its_pane_beneath_it() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Palette::messages();
        let draw = || {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::Area::new(egui::Id::new("menu"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(egui::pos2(30.0, 30.0))
                    .show(ui.ctx(), |ui| {
                        crate::ui::widgets::menu_frame(&palette).show(ui, |ui| {
                            ui.label("Reply");
                        });
                    });
                under_surfaces(ui.ctx(), &palette);
            });
            output.textures_delta.clear();
            output
        };
        // egui lays a new area out unseen in its first pass.
        let _ = draw();
        let output = draw();
        let callbacks = output
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                egui::Shape::Vec(shapes) => {
                    matches!(shapes.first(), Some(egui::Shape::Callback(_)))
                }
                _ => false,
            })
            .count();
        assert_eq!(callbacks, 1);
    }
}
