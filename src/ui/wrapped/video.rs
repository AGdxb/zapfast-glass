//! Render only the Wrapped stage, before chrome, toasts and overlays.
//! The frame number is the clock. Backpressure slows export without skipping animation.
use super::*;
use eframe::{
    egui_glow,
    glow::{self, HasContext},
};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
};

const FPS: usize = 24;
const DETAILS: usize = 4 * FPS;
const MAX_FRAMES: usize = 60 * FPS;

// Keep brief shows legible and fit even the fullest group into a minute.
// Sample across the full timeline, including every podium and the final card.
fn output_frames(source: usize) -> usize {
    source.div_ceil(2).min(MAX_FRAMES)
}

fn source_frame(frame: usize, total: usize, source: usize) -> usize {
    frame.min(total - 1) * (source - 1) / (total - 1)
}

#[cfg(test)]
#[test]
fn wrapped_video_includes_both_ends_and_all_details_in_a_minute() {
    for seconds in [48, 101, 204, 212] {
        let source = seconds * FPS;
        let total = output_frames(source);
        assert!(total <= 60 * FPS);
        assert_eq!(source_frame(0, total, source), 0);
        assert_eq!(source_frame(total - 1, total, source), source - 1);
        assert!(
            (1..total)
                .all(|i| source_frame(i, total, source) - source_frame(i - 1, total, source) <= 4)
        );
    }
}

struct SceneTime {
    slide: Slide,
    start: usize,
    frames: usize,
    details: usize,
}

fn timeline(about: &Subject<'_>) -> Vec<SceneTime> {
    let mut start = 0;
    Slide::programme(about.report, about.group)
        .into_iter()
        .map(|slide| {
            let details = match slide {
                Slide::People => about.report.people.len().min(8),
                Slide::Awards => copy::given(about.report, 12).len(),
                _ => 0,
            };
            let seconds = slide.length().unwrap_or(match slide {
                Slide::Cover => 5.0,
                Slide::Finale => 7.0,
                Slide::Versus => 9.0,
                _ => 6.0,
            });
            let frames = (seconds * FPS as f32) as usize + details * DETAILS;
            let span = SceneTime {
                slide,
                start,
                frames,
                details,
            };
            start += frames;
            span
        })
        .collect()
}

pub(super) struct Movie {
    scenes: Vec<SceneTime>,
    source: usize,
    total: usize,
    size: [i32; 2],
    frame: Arc<AtomicUsize>,
    frames: Option<SyncSender<Vec<u8>>>,
    result: Receiver<Result<tempfile::TempPath, String>>,
    ready: Option<PathBuf>,
    hand: Hand,
}

fn encode(
    dir: &Path,
    [w, h]: [i32; 2],
    total: usize,
    frames: Receiver<Vec<u8>>,
) -> Result<tempfile::TempPath, String> {
    std::fs::create_dir_all(dir).map_err(|_| "Couldn’t create the video folder")?;
    let file = tempfile::Builder::new()
        .prefix("Wrapped-")
        .suffix(".mp4")
        .tempfile_in(dir)
        .map_err(|_| "Couldn’t create a video file")?
        .into_temp_path();
    let ffmpeg = [
        "/opt/homebrew/bin/ffmpeg",
        "/usr/local/bin/ffmpeg",
        "/usr/bin/ffmpeg",
    ]
    .into_iter()
    .find(|p| Path::new(p).is_file())
    .unwrap_or("ffmpeg");
    let mut process = Command::new(ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{w}x{h}"),
            "-framerate",
            &FPS.to_string(),
            "-i",
            "pipe:0",
            "-an",
            "-filter_threads",
            "2",
            "-vf",
            "vflip,scale=1280:720:flags=lanczos,format=yuv420p",
            "-c:v",
            "libx264",
            "-threads",
            "3",
            "-preset",
            "veryfast",
            "-crf",
            "19",
            "-maxrate",
            "1800k",
            "-bufsize",
            "3600k",
            "-movflags",
            "+faststart",
        ])
        .arg(&file)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Install FFmpeg with H.264 support to export video")?;
    let mut pipe = process.stdin.take().expect("piped stdin");
    for _ in 0..total {
        let Ok(bytes) = frames.recv() else {
            let _ = process.kill();
            let _ = process.wait();
            return Err("Export cancelled".into());
        };
        if pipe.write_all(&bytes).is_err() {
            let _ = process.kill();
            let _ = process.wait();
            return Err("Video encoding failed. Check disk space and FFmpeg.".into());
        }
    }
    drop(pipe);
    if process.wait().is_ok_and(|status| status.success()) {
        Ok(file)
    } else {
        Err("Couldn’t finish the video".into())
    }
}

impl Movie {
    pub(super) fn new(
        ctx: &egui::Context,
        about: &Subject<'_>,
        dir: PathBuf,
        rivals: Option<[usize; 2]>,
    ) -> Self {
        let scenes = timeline(about);
        let source = scenes.iter().map(|s| s.frames).sum();
        let total = output_frames(source);
        let extent = ctx.content_rect().size() * ctx.pixels_per_point();
        let scale = ((extent.x / 32.0).min(extent.y * 0.84 / 18.0).floor() as i32).clamp(1, 40);
        let size = [32 * scale, 18 * scale];
        let (sender, receiver) = mpsc::sync_channel(2);
        let (done, result) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(encode(&dir, size, total, receiver));
        });
        Self {
            scenes,
            source,
            total,
            size,
            frame: Arc::default(),
            frames: Some(sender),
            result,
            ready: None,
            hand: Hand {
                posing: true,
                filming: true,
                rivals,
                ..Default::default()
            },
        }
    }

    fn capture(&self, ui: &egui::Ui, rect: Rect, index: usize) {
        let Some(sender) = self.frames.clone() else {
            return;
        };
        let counter = self.frame.clone();
        let [w, h] = self.size;
        ui.painter().add(egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                let area = info.viewport_in_pixels();
                if counter.load(Ordering::Acquire) != index {
                    return;
                }
                if area.width_px != w || area.height_px != h {
                    counter.store(usize::MAX, Ordering::Release);
                    return;
                }
                let mut pixels = vec![0u8; (w * h * 4) as usize];
                // SAFETY: egui's GL context is current here. RGBA has four bytes
                // per pixel, rows are aligned, and the buffer fits the viewport.
                unsafe {
                    painter.gl().read_pixels(
                        area.left_px,
                        area.from_bottom_px,
                        w,
                        h,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelPackData::Slice(Some(&mut pixels)),
                    );
                }
                if sender.try_send(pixels).is_ok() {
                    counter.store(index + 1, Ordering::Release);
                }
            })),
        }));
    }

    pub(super) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        about: &Subject<'_>,
        cast: &Cast,
    ) -> Result<bool, String> {
        let outer = ui.ctx().content_rect();
        let ppp = ui.ctx().pixels_per_point();
        let index = self.frame.load(Ordering::Acquire);
        if index > self.total {
            return Err("Window changed size. Please export again.".into());
        }
        if index == self.total {
            self.frames = None;
        }
        if self.ready.is_none() {
            match self.result.try_recv() {
                Ok(result) => {
                    self.ready = Some(result?.keep().map_err(|_| "Couldn’t keep the video")?)
                }
                Err(mpsc::TryRecvError::Disconnected) => return Err("Video export stopped".into()),
                _ => ui.ctx().request_repaint(),
            }
        }
        ui.painter().rect_filled(outer, 0.0, DUSK[2]);
        let size = vec2(self.size[0] as f32, self.size[1] as f32) / ppp;
        let min = outer.center() - size * 0.5;
        let rect = Rect::from_min_size(
            egui::pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp),
            size,
        );
        let unit = (outer.width() / 850.0).min(outer.height() / 660.0).min(1.2);
        if let Some(path) = &self.ready {
            let mut stage = Stage {
                ui,
                palette: &app.palette,
                cast,
                scene: Slide::Finale.scene(),
                screen: outer,
                unit,
                w: outer.width() / unit,
                h: outer.height() / unit,
                t: 5.0,
                clock: 5.0,
            };
            let (x, y) = (stage.w / 2.0, stage.h / 2.0);
            stage.title(
                "Your video is ready",
                (x, y - 120.0),
                egui::Align2::CENTER_CENTER,
                48.0,
                700.0,
                Color32::WHITE,
                0.0,
            );
            let seconds = self.total / FPS;
            stage.put(
                &format!("MP4   ·   720p   ·   {}:{:02}", seconds / 60, seconds % 60),
                outer.center() - vec2(0.0, 70.0 * unit),
                egui::Align2::CENTER_CENTER,
                stage.small(20.0),
                Color32::WHITE,
            );
            if scenes::pill(
                &mut stage,
                "video-send",
                "Send to chat",
                (x, y + 10.0),
                0.0,
                true,
            ) {
                app.actions.push(Action::StageWrappedVideo {
                    chat: about.chat.to_owned(),
                    path: path.clone(),
                });
                return Ok(false);
            }
            if scenes::pill(
                &mut stage,
                "video-save",
                "Save video…",
                (x, y + 82.0),
                0.0,
                false,
            ) {
                let name = about.report.year.map_or_else(
                    || "Wrapped.mp4".into(),
                    |year| format!("Wrapped {year}.mp4"),
                );
                app.actions.push(Action::SaveAttachmentAs {
                    path: path.clone(),
                    name,
                });
            }
            return Ok(!scenes::pill(
                &mut stage,
                "video-done",
                "Done",
                (x, y + 146.0),
                0.0,
                false,
            ));
        }
        if !outer.expand(0.5 / ppp).contains_rect(rect) {
            return Err("Window too small. Enlarge it and export again.".into());
        }
        let frame = source_frame(index, self.total, self.source);
        let n = self.scenes.partition_point(|span| span.start <= frame) - 1;
        let span = &self.scenes[n];
        let scene = span.slide.scene();
        let local = frame - span.start;
        let time = local as f32 / FPS as f32;
        // Ambient movement stays gentle while reveals follow the cut.
        let clock = index as f32 / FPS as f32;
        let before = if n == 0 {
            DUSK
        } else {
            self.scenes[n - 1].slide.scene().tones
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect);
        child.painter().rect_filled(rect, 0.0, scene.tones[0]);
        child.painter().add(gl::ground(
            rect,
            Ground {
                tones: scene.tones,
                before,
                spread: ease(time / FLOW),
                from: rect.center_bottom(),
                time: clock,
                opacity: 1.0,
            },
        ));
        let scale = rect.height() / 700.0;
        let mut stage = Stage {
            ui: &mut child,
            palette: &app.palette,
            cast,
            scene,
            screen: rect,
            unit: scale,
            w: rect.width() / scale,
            h: 700.0,
            t: time - 0.18,
            clock,
        };
        self.hand.open = local.checked_sub(5 * FPS).and_then(|at| {
            let i = at / DETAILS;
            (i < span.details).then_some((i, (5 * FPS + i * DETAILS) as f32 / FPS as f32 - 0.18))
        });
        span.slide.play(&mut stage, about, &mut self.hand);
        if index < self.total {
            self.capture(ui, rect, index);
        }
        let pct = index * 100 / self.total;
        let label = if index == self.total {
            "Finishing video…".into()
        } else {
            format!(
                "Exporting video   {pct}%    ·    Scene {} of {}",
                n + 1,
                self.scenes.len()
            )
        };
        let at = egui::pos2(outer.center().x, (outer.bottom() + rect.bottom()) * 0.5);
        ui.painter().text(
            at,
            egui::Align2::CENTER_CENTER,
            label,
            theme::semibold(16.0 * unit),
            Color32::WHITE,
        );
        let cancel = Rect::from_center_size(
            egui::pos2(outer.right() - 64.0 * unit, at.y),
            vec2(98.0, 36.0) * unit,
        );
        let response = ui
            .interact(
                cancel,
                egui::Id::unique("cancel-wrapped-video"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            cancel,
            18.0 * unit,
            Color32::from_white_alpha(if response.hovered() { 68 } else { 34 }),
        );
        ui.painter().text(
            cancel.center(),
            egui::Align2::CENTER_CENTER,
            "Cancel",
            theme::semibold(15.0 * unit),
            Color32::WHITE,
        );
        Ok(!response.clicked())
    }
}
