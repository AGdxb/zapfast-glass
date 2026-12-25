//! Custom: a show as a video, tall as a phone.
//!
//! The scenes are played again on a stage of their own, off screen and as
//! large as the video, whatever the window's size: a second egui context lays
//! a frame out, a second painter draws it into a texture, and a thread turns
//! what comes back into H.264 with the encoder video calls use. The frame's
//! number is its clock, so a slow computer takes longer and drops nothing.
//!
//! After an idea by @shauryajmathur, who also worked out which details a
//! video opens by itself.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Align2, Color32, Rect, vec2};

use super::gl::{self, Ground};
use super::scenes::{Hand, Slide, Subject, pill};
use super::stage::{Cast, Stage, ease};
use super::{DUSK, FLOW, copy, encode};
use crate::app::App;
use crate::model::Action;
use crate::theme::Palette;

pub(super) const WIDE: usize = 1080;
pub(super) const HIGH: usize = 1920;
pub(super) const FPS: usize = 30;
/// Pixels to a point of the stage off screen.
const SCALE: f32 = 2.0;
/// How many frames may be on their way at a time, eight megabytes each.
const AHEAD: usize = 8;

/// How long a person's file, and an award's podium, stay open.
const FILE: f32 = 3.0;
const PODIUM: f32 = 2.8;

/// One scene's place in the video, in frames.
struct Shot {
    slide: Slide,
    start: usize,
    frames: usize,
    /// Until when nothing is open, how many things open one after the other,
    /// and for how long each.
    overview: usize,
    details: usize,
    each: usize,
}

/// Every scene for as long as it takes to read, everybody's file, and in a
/// small group the first awards' podiums.
fn cut(about: &Subject<'_>) -> Vec<Shot> {
    let people = about.report.people.len().min(8);
    let frames = |seconds: f32| (seconds * FPS as f32).round() as usize;
    let mut start = 0;
    Slide::programme(about.report, about.group)
        .into_iter()
        .map(|slide| {
            let seconds = match slide {
                Slide::Cover => 3.4,
                Slide::Volume | Slide::Months | Slide::Clock | Slide::Streak => 4.4,
                Slide::Words | Slide::Emoji | Slide::Media => 4.4,
                Slide::Records | Slide::Ranking | Slide::Duos | Slide::Catchphrases => 5.0,
                Slide::People => 3.2,
                Slide::Awards => 5.0,
                Slide::Versus => 5.4,
                Slide::Finale => 5.0,
            };
            let (details, each) = match slide {
                Slide::People => (people, FILE),
                Slide::Awards if people <= 5 => {
                    (copy::given(about.report, 10).len().min(3), PODIUM)
                }
                _ => (0, 0.0),
            };
            let (overview, each) = (frames(seconds), frames(each));
            let shot = Shot {
                slide,
                start,
                frames: overview + details * each,
                overview,
                details,
                each,
            };
            start += shot.frames;
            shot
        })
        .collect()
}

/// The cut show, which can be drawn at any of its frames.
struct Film {
    shots: Vec<Shot>,
    total: usize,
    rivals: Option<[usize; 2]>,
}

impl Film {
    fn new(about: &Subject<'_>, rivals: Option<[usize; 2]>) -> Self {
        let shots = cut(about);
        let total = shots.iter().map(|shot| shot.frames).sum();
        Self {
            shots,
            total,
            rivals,
        }
    }

    /// Draws frame `index` into `rect` of `ui`.
    fn draw(
        &self,
        ui: &mut egui::Ui,
        rect: Rect,
        index: usize,
        palette: &Palette,
        about: &Subject<'_>,
        cast: &Cast,
    ) {
        let index = index.min(self.total - 1);
        let nth = self.shots.partition_point(|shot| shot.start <= index) - 1;
        let shot = &self.shots[nth];
        let scene = shot.slide.scene();
        let local = index - shot.start;
        let since = local as f32 / FPS as f32;
        // The show's own clocks: the scene's, and the one that never stops.
        // The cover is well on its way when it starts: a chat shows what is
        // there after a second.
        let ahead = if shot.slide == Slide::Cover {
            0.9
        } else {
            -0.18
        };
        let (t, clock) = (since + ahead, index as f32 / FPS as f32);
        let before = match nth.checked_sub(1) {
            Some(last) => self.shots[last].slide.scene().tones,
            None => DUSK,
        };
        let mut stage = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        stage.set_clip_rect(rect.intersect(ui.clip_rect()));
        stage.painter().rect_filled(rect, 0.0, scene.tones[0]);
        stage.painter().add(gl::ground(
            rect,
            Ground {
                tones: scene.tones,
                before,
                // The first picture is what a chat shows of the video.
                spread: if nth == 0 { 1.0 } else { ease(since / FLOW) },
                from: rect.center_bottom(),
                time: clock,
                opacity: 1.0,
            },
        ));
        let mut hand = Hand {
            posing: true,
            filming: true,
            rivals: self.rivals,
            open: local
                .checked_sub(shot.overview)
                .filter(|_| shot.details > 0)
                .map(|over| {
                    let open = (over / shot.each).min(shot.details - 1);
                    let from = (shot.overview + open * shot.each) as f32 / FPS as f32;
                    (open, from - 0.18)
                }),
            ..Hand::default()
        };
        // The measures a window of this shape would have.
        let unit = (rect.height() / 700.0).min(rect.width() / 620.0);
        let mut stage = Stage {
            ui: &mut stage,
            palette,
            cast,
            scene,
            screen: rect,
            unit,
            w: rect.width() / unit,
            h: rect.height() / unit,
            t,
            clock,
        };
        shot.slide.play(&mut stage, about, &mut hand);
    }
}

/// One frame laid out, on its way to the painter.
struct Take {
    primitives: Vec<egui::ClippedPrimitive>,
    textures: egui::TexturesDelta,
    /// Whether it is part of the video; if not, it only brought pictures.
    kept: bool,
}

impl Drop for Take {
    fn drop(&mut self) {
        // Whoever cancels a video wants none of its pictures; egui takes ones
        // left over for a mistake.
        self.textures.clear();
    }
}

/// Where the scenes are laid out: an egui context as large as the video,
/// with the window's fonts and style and pictures of its own.
struct Studio {
    ctx: egui::Context,
    /// Pictures and emoji load in the background. Filming starts when a
    /// dozen passes over the whole film have asked for nothing new.
    known: usize,
    quiet: usize,
    passes: usize,
}

impl Studio {
    fn new(window: &egui::Context) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(window.fonts(|fonts| fonts.definitions().clone()));
        ctx.set_global_style(window.global_style());
        crate::bounded_image::install(&ctx);
        Self {
            ctx,
            known: 0,
            quiet: 0,
            passes: 0,
        }
    }

    fn take(
        &self,
        film: &Film,
        index: usize,
        kept: bool,
        palette: &Palette,
        about: &Subject<'_>,
        cast: &Cast,
    ) -> Take {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(WIDE as f32, HIGH as f32) / SCALE);
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(index as f64 / FPS as f64),
            predicted_dt: 1.0 / FPS as f32,
            max_texture_side: Some(4096),
            ..Default::default()
        };
        if let Some(window) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            window.native_pixels_per_point = Some(SCALE);
        }
        let output = self.ctx.run_ui(input, |ui| {
            film.draw(ui, screen, index, palette, about, cast);
        });
        Take {
            primitives: self.ctx.tessellate(output.shapes, output.pixels_per_point),
            textures: output.textures_delta,
            kept,
        }
    }

    /// Lays out how every scene ends, so that every picture in them is asked
    /// for. Returns whether all of them are there.
    fn rehearse(
        &mut self,
        film: &Film,
        palette: &Palette,
        about: &Subject<'_>,
        cast: &Cast,
        takes: &mut VecDeque<Take>,
    ) -> bool {
        for shot in &film.shots {
            let mut ends = vec![shot.start + shot.overview - 1];
            ends.extend(
                (1..=shot.details).map(|nth| shot.start + shot.overview + nth * shot.each - 1),
            );
            for index in ends {
                takes.push_back(self.take(film, index, false, palette, about, cast));
            }
        }
        self.passes += 1;
        let known = self.ctx.tex_manager().read().num_allocated();
        if known != self.known || self.ctx.has_pending_images() {
            self.known = known;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        // A picture that never comes is not worth waiting for.
        self.quiet >= 12 || self.passes >= 300
    }
}

/// What the window's own painter does between two of its frames: the film's
/// frames laid out and waiting, and what they are drawn with.
#[derive(Default)]
struct Belt {
    takes: VecDeque<Take>,
    camera: Option<Camera>,
    /// Gone when the last frame has been sent, or filming has failed.
    encoder: Option<SyncSender<Vec<u8>>>,
    /// Frames the encoder has done with, to draw the next ones into.
    spare: Option<Receiver<Vec<u8>>>,
    left: usize,
    failed: bool,
}

/// The texture the film is drawn into, and a painter that knows the studio's
/// fonts and pictures.
pub(super) struct Camera {
    painter: egui_glow::Painter,
    frame: glow::Framebuffer,
    texture: glow::Texture,
}

impl Camera {
    /// # Safety
    /// `gl` is current on this thread.
    unsafe fn new(gl: &Arc<glow::Context>) -> Option<Self> {
        let painter = egui_glow::Painter::new(Arc::clone(gl), "", None, false)
            .inspect_err(|error| log::warn!("no painter for the video: {error}"))
            .ok()?;
        unsafe {
            let window = gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING);
            let texture = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                WIDE as i32,
                HIGH as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            for side in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, side, glow::LINEAR as i32);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            let frame = gl.create_framebuffer().ok()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            let whole =
                gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            gl.bind_framebuffer(glow::FRAMEBUFFER, window);
            let mut camera = Self {
                painter,
                frame,
                texture,
            };
            if !whole {
                log::warn!("no framebuffer for the video");
                camera.strike(gl);
                return None;
            }
            Some(camera)
        }
    }

    /// Draws one take, and returns its pixels if the video wants them: rows
    /// of red, green, blue and alpha from the bottom up.
    ///
    /// # Safety
    /// `gl` is current on this thread and is the one this was made with.
    unsafe fn shoot(
        &mut self,
        gl: &glow::Context,
        take: &mut Take,
        spare: Option<Vec<u8>>,
    ) -> Option<Vec<u8>> {
        let size = [WIDE as u32, HIGH as u32];
        unsafe {
            let window = gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.frame));
            if take.kept {
                self.painter.clear(size, [0.0, 0.0, 0.0, 1.0]);
            } else {
                take.primitives.clear();
            }
            self.painter.paint_and_update_textures(
                size,
                SCALE,
                &take.primitives,
                &mut take.textures,
            );
            let pixels = take.kept.then(|| {
                let mut pixels = spare.unwrap_or_else(|| vec![0; WIDE * HIGH * 4]);
                gl.read_pixels(
                    0,
                    0,
                    WIDE as i32,
                    HIGH as i32,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut pixels)),
                );
                pixels
            });
            gl.bind_framebuffer(glow::FRAMEBUFFER, window);
            pixels
        }
    }

    /// Gives everything back to the graphics card.
    ///
    /// # Safety
    /// As for [`Self::shoot`].
    pub(super) unsafe fn strike(&mut self, gl: &glow::Context) {
        self.painter.destroy();
        unsafe {
            gl.delete_framebuffer(self.frame);
            gl.delete_texture(self.texture);
        }
    }
}

fn open(belt: &Mutex<Belt>) -> MutexGuard<'_, Belt> {
    belt.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Belt {
    /// Shoots whatever waits. Runs on the painting thread.
    fn run(&mut self, gl: &Arc<glow::Context>) {
        if self.takes.is_empty() || self.failed {
            return;
        }
        if self.camera.is_none() {
            // SAFETY: a paint callback runs with its context current.
            self.camera = unsafe { Camera::new(gl) };
        }
        let Some(camera) = &mut self.camera else {
            self.failed = true;
            self.encoder = None;
            return;
        };
        while let Some(mut take) = self.takes.pop_front() {
            let spare = self.spare.as_ref().and_then(|spare| spare.try_recv().ok());
            // SAFETY: as above, and the window keeps one context for good.
            if let Some(pixels) = unsafe { camera.shoot(gl, &mut take, spare) } {
                if let Some(encoder) = &self.encoder {
                    // The encoder says itself why it stopped listening.
                    let _ = encoder.send(pixels);
                }
                self.left -= 1;
            }
        }
        if self.left == 0 {
            self.encoder = None;
        }
    }
}

/// A finished video.
struct Reel {
    path: PathBuf,
    bytes: u64,
    /// When it was ready, by the window's clock: it plays from there.
    since: f64,
}

/// A video being made, and then shown.
pub(super) struct Movie {
    film: Film,
    studio: Studio,
    rehearsed: bool,
    belt: Arc<Mutex<Belt>>,
    /// Frames laid out so far.
    next: usize,
    encoded: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    result: Receiver<Result<tempfile::TempPath, String>>,
    reel: Option<Reel>,
}

impl Movie {
    pub(super) fn new(
        window: &egui::Context,
        about: &Subject<'_>,
        folder: PathBuf,
        rivals: Option<[usize; 2]>,
    ) -> Self {
        let film = Film::new(about, rivals);
        let (frames, drawn) = mpsc::sync_channel(AHEAD);
        let (used, spare) = mpsc::channel();
        let (done, result) = mpsc::channel();
        let encoded = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let studio = Studio::new(window);
        let started = std::thread::Builder::new()
            .name("wrapped-video".into())
            .spawn({
                let (total, window) = (film.total, window.clone());
                let (encoded, stop) = (Arc::clone(&encoded), Arc::clone(&stop));
                move || {
                    #[cfg(target_os = "macos")]
                    let _busy = crate::macos::Busy::new("Making a video");
                    let begun = Instant::now();
                    let made = encode::film(&folder, &drawn, &used, total, &encoded, &stop);
                    log::info!("video: {total} frames in {:.1?}", begun.elapsed());
                    let _ = done.send(made);
                    window.request_repaint();
                }
            });
        if let Err(error) = started {
            log::warn!("no thread for the video: {error}");
        }
        Self {
            studio,
            rehearsed: false,
            belt: Arc::new(Mutex::new(Belt {
                encoder: Some(frames),
                spare: Some(spare),
                left: film.total,
                ..Belt::default()
            })),
            film,
            next: 0,
            encoded,
            stop,
            result,
            reel: None,
        }
    }

    /// Lays out the next few frames and has them drawn once this one is.
    fn shoot(&mut self, ui: &egui::Ui, palette: &Palette, about: &Subject<'_>, cast: &Cast) {
        let begun = Instant::now();
        let mut belt = open(&self.belt);
        if !self.rehearsed {
            self.rehearsed =
                self.studio
                    .rehearse(&self.film, palette, about, cast, &mut belt.takes);
        }
        // Only as far ahead as the encoder can follow, and leaving the
        // window time to stay alive.
        while self.rehearsed
            && self.next < self.film.total
            && self.next < self.encoded.load(Ordering::Acquire) + AHEAD
            && begun.elapsed() < Duration::from_millis(9)
        {
            let take = self
                .studio
                .take(&self.film, self.next, true, palette, about, cast);
            belt.takes.push_back(take);
            self.next += 1;
        }
        if belt.takes.is_empty() {
            return;
        }
        let belt = Arc::clone(&self.belt);
        ui.painter().add(egui::PaintCallback {
            rect: ui.clip_rect(),
            callback: Arc::new(egui_glow::CallbackFn::new(move |_, painter| {
                open(&belt).run(painter.gl());
            })),
        });
    }

    /// Plays one frame of the making, or of what was made. Returns whether
    /// there is more to show, or why there is no video.
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        about: &Subject<'_>,
        cast: &Cast,
    ) -> Result<bool, String> {
        let palette = app.palette;
        let screen = ui.ctx().content_rect();
        let now = ui.input(|input| input.time);
        ui.ctx().request_repaint();
        if self.reel.is_none() {
            match self.result.try_recv() {
                Ok(made) => {
                    let path = made?
                        .keep()
                        .map_err(|error| format!("The video could not be kept: {error}"))?;
                    self.reel = Some(Reel {
                        bytes: std::fs::metadata(&path).map_or(0, |file| file.len()),
                        path,
                        since: now,
                    });
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.shoot(ui, &palette, about, cast);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("The video could not be made".into());
                }
            }
            if open(&self.belt).failed {
                return Err("Your graphics card could not draw the video".into());
            }
        }

        let scene = Slide::Finale.scene();
        ui.painter().rect_filled(screen, 0.0, scene.tones[0]);
        ui.painter().add(gl::ground(
            screen,
            Ground {
                tones: scene.tones,
                before: scene.tones,
                spread: 1.0,
                from: screen.center(),
                time: now as f32 % 1_000.0,
                opacity: 1.0,
            },
        ));
        let unit = (screen.height() / 700.0).min(screen.width() / 620.0);
        let (w, h) = (screen.width() / unit, screen.height() / unit);
        let beside = w >= 860.0;
        // The video itself on the left, or above, and what to do with it.
        let high = if beside { h - 96.0 } else { h - 330.0 };
        let wide = high * WIDE as f32 / HIGH as f32;
        let (px, x, y) = if beside {
            (w / 2.0 - 190.0, w / 2.0 + wide / 2.0 + 10.0, h / 2.0)
        } else {
            (w / 2.0, w / 2.0, high + 176.0)
        };
        let py = if beside { h / 2.0 } else { 44.0 + high / 2.0 };
        let frame =
            Rect::from_center_size(screen.min + vec2(px, py) * unit, vec2(wide, high) * unit);
        let encoded = self.encoded.load(Ordering::Acquire);
        let index = match &self.reel {
            Some(reel) => ((now - reel.since) * FPS as f64) as usize % self.film.total,
            None => encoded,
        };
        ui.painter().add(
            egui::epaint::Shadow {
                offset: [0, 14],
                blur: 50,
                spread: 0,
                color: Color32::from_black_alpha(120),
            }
            .as_shape(frame, 0.0),
        );
        self.film.draw(ui, frame, index, &palette, about, cast);

        let mut stage = Stage {
            ui,
            palette: &palette,
            cast,
            scene,
            screen,
            unit,
            w,
            h,
            t: self
                .reel
                .as_ref()
                .map_or(60.0, |reel| (now - reel.since) as f32),
            clock: now as f32 % 1_000.0,
        };
        let length = self.film.total / FPS;
        let length = format!("{}:{:02}", length / 60, length % 60);
        let Some(reel) = &self.reel else {
            let share = encoded as f32 / self.film.total as f32;
            stage.title(
                "Making your video",
                (x, y - 74.0),
                Align2::CENTER_CENTER,
                stage.fit("Making your video", 40.0, 350.0),
                380.0,
                scene.ink,
                0.0,
            );
            let track = stage.rect((x, y - 18.0), (300.0, 12.0));
            let round = track.height() / 2.0;
            stage
                .ui
                .painter()
                .rect_filled(track, round, scene.ink.gamma_multiply(0.22));
            let mut done = track;
            done.set_width((track.width() * share).max(track.height()));
            stage.ui.painter().rect_filled(done, round, scene.pop);
            let line = if self.rehearsed {
                format!("{:.0}%  ·  {length} long", share * 100.0)
            } else {
                "Collecting everybody…".to_owned()
            };
            stage.put(
                &line,
                stage.at(x, y + 14.0),
                Align2::CENTER_CENTER,
                stage.small(17.0),
                scene.dim(),
            );
            return Ok(!pill(
                &mut stage,
                "video-stop",
                "Cancel",
                (x, y + 66.0),
                0.0,
                false,
            ));
        };
        stage.title(
            "Your video is ready",
            (x, y - 140.0),
            Align2::CENTER_CENTER,
            stage.fit("Your video is ready", 40.0, 350.0),
            380.0,
            scene.ink,
            0.0,
        );
        stage.say(
            &format!("{length}  ·  {}", crate::util::bytes(reel.bytes)),
            (x, y - 108.0),
            Align2::CENTER_TOP,
            stage.small(17.0),
            350.0,
            scene.dim(),
            0.2,
        );
        if pill(
            &mut stage,
            "video-send",
            "Send to the chat",
            (x, y - 30.0),
            0.2,
            true,
        ) {
            app.actions.push(Action::StageWrappedVideo {
                chat: about.chat.to_owned(),
                path: reel.path.clone(),
            });
            return Ok(false);
        }
        if pill(
            &mut stage,
            "video-save",
            "Save video…",
            (x, y + 38.0),
            0.3,
            false,
        ) {
            app.actions.push(Action::SaveAttachmentAs {
                path: reel.path.clone(),
                name: match about.report.year {
                    Some(year) => format!("{} {year}, wrapped.mp4", about.title),
                    None => format!("{}, wrapped.mp4", about.title),
                },
            });
        }
        Ok(!pill(
            &mut stage,
            "video-done",
            "Back to the show",
            (x, y + 94.0),
            0.4,
            false,
        ))
    }
}

impl Drop for Movie {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let mut belt = open(&self.belt);
        belt.takes.clear();
        belt.encoder = None;
        if let Some(camera) = belt.camera.take() {
            gl::strike(camera);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wrapped::{Entry, Kind, ME, wrap};

    /// A few months in which `people` take turns.
    fn chat(people: usize) -> crate::wrapped::Wrapped {
        let said = [
            "lunch at noon?",
            "that boat again",
            "homework first 😂",
            "pizza!",
        ];
        let entries: Vec<Entry> = (0..900_usize)
            .map(|index| Entry {
                at: 1_772_409_600 + index as i64 * 9_000,
                who: match index % people {
                    0 => ME.to_owned(),
                    other => format!("{other}@s.whatsapp.net"),
                },
                kind: Kind::Text,
                text: said[(index * 7 + index / 5) % said.len()].to_owned(),
                answers: None,
                mentions: Vec::new(),
                reactions: Vec::new(),
            })
            .collect();
        wrap(&entries, &jiff::tz::TimeZone::UTC, 1_785_000_000).unwrap()
    }

    #[test]
    fn the_cut_has_no_holes_and_opens_everybodys_file() {
        for (people, group) in [(2, false), (4, true), (9, true)] {
            let wrapped = chat(people);
            let about = Subject {
                report: &wrapped.year,
                title: "Chat",
                chat: "chat",
                picture: None,
                group,
                both: false,
                load: None,
            };
            let film = Film::new(&about, None);
            let mut at = 0;
            for shot in &film.shots {
                assert_eq!(shot.start, at);
                assert_eq!(shot.frames, shot.overview + shot.details * shot.each);
                at += shot.frames;
            }
            assert_eq!(film.total, at);
            assert!(
                (30..=100).contains(&(film.total / FPS)),
                "{}",
                film.total / FPS
            );
            let files = film.shots.iter().find(|shot| shot.slide == Slide::People);
            assert_eq!(files.unwrap().details, people.min(8));
        }
    }
    /// Every letter is drawn once for each size it has, and kept. What the
    /// whole film needs has to stay far from filling the memory.
    #[test]
    fn the_whole_film_needs_few_letters() {
        let palette = Palette::messages();
        let window = egui::Context::default();
        crate::theme::install(&window);
        let mut output = window.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        let wrapped = chat(5);
        let about = Subject {
            report: &wrapped.year,
            title: "Chat",
            chat: "chat",
            picture: None,
            group: true,
            both: false,
            load: None,
        };
        let film = Film::new(&about, None);
        let studio = Studio::new(&window);
        for index in (0..film.total).step_by(3) {
            studio.take(&film, index, true, &palette, &about, &Cast::new());
        }
        let full = studio.ctx.fonts(|fonts| fonts.font_atlas_fill_ratio());
        assert!(
            full < 0.75,
            "the letters fill {full} of the largest texture"
        );
    }
}
