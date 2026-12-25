//! Custom: pictures into an MP4: H.264 from the encoder video calls use, and
//! the writer of the library that reads videos here. Nothing else has to be
//! installed.

use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};

use openh264::encoder::{
    BitRate, Complexity, EncodedBitStream, Encoder, EncoderConfig, FrameRate, IntraFramePeriod,
    Profile, QpRange, RateControlMode, VuiConfig,
};
use openh264::formats::YUVSource;

use super::video::{FPS, HIGH, WIDE};

/// What the encoder may spend. Flat colours and type need less, and get it.
const BITRATE: u32 = 6_000_000;
/// A second in the MP4's own time, which every frame rate divides.
const SECOND: u32 = 30_000;

/// Takes `total` pictures, handing each back once it is `used`, and returns the
/// finished file, which is deleted if nobody keeps it.
pub(super) fn film(
    folder: &Path,
    pictures: &Receiver<Vec<u8>>,
    used: &Sender<Vec<u8>>,
    total: usize,
    encoded: &AtomicUsize,
    stop: &AtomicBool,
) -> Result<tempfile::TempPath, String> {
    let failed = |what: &str, error: &dyn std::fmt::Display| {
        log::warn!("video: {what}: {error}");
        format!("The video could not be made: {error}")
    };
    std::fs::create_dir_all(folder).map_err(|error| failed("folder", &error))?;
    let file = tempfile::Builder::new()
        .prefix("Wrapped-")
        .suffix(".mp4")
        .tempfile_in(folder)
        .map_err(|error| failed("file", &error))?;
    let (file, path) = file.into_parts();
    let mut reel = Reel::new(BufWriter::new(file)).map_err(|error| failed("start", &error))?;
    let mut encoder = encoder().map_err(|error| failed("encoder", &error))?;
    let mut planes = Planes::new(WIDE, HIGH);
    for _ in 0..total {
        let picture = pictures.recv();
        if stop.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        // The painter gave up; the window says why.
        let picture = picture.map_err(|_| "The video could not be made".to_owned())?;
        planes.read(&picture);
        let _ = used.send(picture);
        let unit = encoder
            .encode(&planes)
            .map_err(|error| failed("frame", &error))?;
        reel.add(&unit).map_err(|error| failed("write", &error))?;
        encoded.fetch_add(1, Ordering::Release);
    }
    reel.end().map_err(|error| failed("end", &error))?;
    Ok(path)
}

fn encoder() -> Result<Encoder, openh264::Error> {
    let config = EncoderConfig::new()
        // What every phone WhatsApp runs on decodes.
        .profile(Profile::Baseline)
        .complexity(Complexity::Medium)
        .rate_control_mode(RateControlMode::Quality)
        .bitrate(BitRate::from_bps(BITRATE))
        .qp(QpRange::new(14, 34))
        .max_frame_rate(FrameRate::from_hz(FPS as f32))
        .intra_frame_period(IntraFramePeriod::from_num_frames(2 * FPS as u32))
        .skip_frames(false)
        .vui(VuiConfig::bt709());
    Encoder::with_api_config(openh264::OpenH264API::from_source(), config)
}

/// The file being written.
struct Reel<W: Write + std::io::Seek> {
    out: mp4::Mp4Writer<W>,
    frames: u64,
}

impl<W: Write + std::io::Seek> Reel<W> {
    fn new(out: W) -> mp4::Result<Self> {
        let brand = |name: &[u8; 4]| mp4::FourCC { value: *name };
        let config = mp4::Mp4Config {
            major_brand: brand(b"isom"),
            minor_version: 512,
            compatible_brands: [b"isom", b"iso2", b"avc1", b"mp41"].map(brand).to_vec(),
            timescale: SECOND,
        };
        Ok(Self {
            out: mp4::Mp4Writer::write_start(out, &config)?,
            frames: 0,
        })
    }

    fn add(&mut self, unit: &EncodedBitStream<'_>) -> mp4::Result<()> {
        let mut sample = Vec::new();
        let (mut sequence, mut picture) = (Vec::new(), Vec::new());
        let mut whole = false;
        for layer in (0..unit.num_layers()).filter_map(|index| unit.layer(index)) {
            for nal in (0..layer.nal_count()).filter_map(|index| layer.nal_unit(index)) {
                // Without the start code; an MP4 says how long each unit is.
                let start = nal
                    .iter()
                    .position(|byte| *byte == 1)
                    .map_or(0, |at| at + 1);
                let nal = &nal[start..];
                match nal.first().map(|head| head & 0x1f) {
                    None => {}
                    Some(7) => sequence = nal.to_vec(),
                    Some(8) => picture = nal.to_vec(),
                    Some(kind) => {
                        whole |= kind == 5;
                        sample.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                        sample.extend_from_slice(nal);
                    }
                }
            }
        }
        if self.frames == 0 {
            self.out.add_track(&mp4::TrackConfig {
                track_type: mp4::TrackType::Video,
                timescale: SECOND,
                language: "und".into(),
                media_conf: mp4::MediaConfig::AvcConfig(mp4::AvcConfig {
                    width: WIDE as u16,
                    height: HIGH as u16,
                    seq_param_set: sequence,
                    pic_param_set: picture,
                }),
            })?;
        }
        let long = SECOND / FPS as u32;
        self.out.write_sample(
            1,
            &mp4::Mp4Sample {
                start_time: self.frames * u64::from(long),
                duration: long,
                rendering_offset: 0,
                is_sync: whole,
                bytes: sample.into(),
            },
        )?;
        self.frames += 1;
        Ok(())
    }

    fn end(mut self) -> mp4::Result<()> {
        self.out.write_end()?;
        self.out.into_writer().flush()?;
        Ok(())
    }
}

/// One picture as the encoder reads it: brightness, and colour at half size.
struct Planes {
    wide: usize,
    high: usize,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

impl Planes {
    fn new(wide: usize, high: usize) -> Self {
        let colour = wide / 2 * (high / 2);
        Self {
            wide,
            high,
            y: vec![0; wide * high],
            u: vec![0; colour],
            v: vec![0; colour],
        }
    }

    /// Takes rows of red, green, blue and alpha from the bottom up, on a few
    /// threads: this is as much work as the encoding.
    fn read(&mut self, picture: &[u8]) {
        const BANDS: usize = 4;
        let (wide, high) = (self.wide, self.high);
        // Pairs of rows, which share their colour.
        let pairs = (high / 2).div_ceil(BANDS);
        std::thread::scope(|scope| {
            for (band, ((y, u), v)) in self
                .y
                .chunks_mut(pairs * 2 * wide)
                .zip(self.u.chunks_mut(pairs * wide / 2))
                .zip(self.v.chunks_mut(pairs * wide / 2))
                .enumerate()
            {
                scope.spawn(move || {
                    let row = |from_top: usize| {
                        let at = (high - 1 - from_top) * wide * 4;
                        &picture[at..at + wide * 4]
                    };
                    for (pair, ((y, u), v)) in y
                        .chunks_exact_mut(2 * wide)
                        .zip(u.chunks_exact_mut(wide / 2))
                        .zip(v.chunks_exact_mut(wide / 2))
                        .enumerate()
                    {
                        let top = (band * pairs + pair) * 2;
                        let (above, below) = y.split_at_mut(wide);
                        two_rows(row(top), row(top + 1), above, below, u, v);
                    }
                });
            }
        });
    }
}

/// BT.709 in the range video uses, 16 to 235, in 256ths.
fn two_rows(
    first: &[u8],
    second: &[u8],
    above: &mut [u8],
    below: &mut [u8],
    u: &mut [u8],
    v: &mut [u8],
) {
    for (row, out) in [(first, above), (second, below)] {
        for (pixel, y) in row.as_chunks::<4>().0.iter().zip(out) {
            let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(u32::from);
            *y = ((47 * r + 157 * g + 16 * b + 128) >> 8) as u8 + 16;
        }
    }
    let squares = first
        .as_chunks::<8>()
        .0
        .iter()
        .zip(second.as_chunks::<8>().0);
    for ((a, b), (u, v)) in squares.zip(u.iter_mut().zip(v)) {
        let sum = |at: usize| {
            i32::from(a[at]) + i32::from(a[at + 4]) + i32::from(b[at]) + i32::from(b[at + 4])
        };
        let (red, green, blue) = (sum(0), sum(1), sum(2));
        *u = (((-26 * red - 86 * green + 112 * blue + 512) >> 10) + 128) as u8;
        *v = (((112 * red - 102 * green - 10 * blue + 512) >> 10) + 128) as u8;
    }
}

impl YUVSource for Planes {
    fn dimensions(&self) -> (usize, usize) {
        (self.wide, self.high)
    }
    fn strides(&self) -> (usize, usize, usize) {
        (self.wide, self.wide / 2, self.wide / 2)
    }
    fn y(&self) -> &[u8] {
        &self.y
    }
    fn u(&self) -> &[u8] {
        &self.u
    }
    fn v(&self) -> &[u8] {
        &self.v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_out_as_video_has_them() {
        for (rgb, yuv) in [
            ([0, 0, 0], [16, 128, 128]),
            ([255, 255, 255], [235, 128, 128]),
            ([255, 0, 0], [63, 102, 240]),
            ([0, 255, 0], [172, 42, 26]),
            ([0, 0, 255], [32, 240, 118]),
        ] {
            let mut planes = Planes::new(8, 8);
            planes.read(&[rgb[0], rgb[1], rgb[2], 255].repeat(64));
            for (plane, wanted) in [&planes.y, &planes.u, &planes.v].into_iter().zip(yuv) {
                assert!(
                    plane.iter().all(|value| value.abs_diff(wanted) <= 1),
                    "{rgb:?}: {plane:?}, not {wanted}"
                );
            }
        }
        // The first row that comes is the last one of the picture.
        let mut picture = vec![0; 8 * 8 * 4];
        picture[..8 * 4].fill(255);
        let mut planes = Planes::new(8, 8);
        planes.read(&picture);
        assert_eq!((planes.y[0], planes.y[63]), (16, 235));
    }

    /// The whole way: what is written is a video this app itself can read,
    /// as long and as large as it should be.
    #[test]
    fn a_film_is_an_mp4_that_plays() {
        let folder = tempfile::tempdir().unwrap();
        let (sender, pictures) = std::sync::mpsc::channel();
        let total = 36;
        for index in 0..total {
            let mut picture = [230, 40, 60, 255].repeat(WIDE * HIGH);
            // Something that moves.
            picture[index * WIDE * 4 * 8..][..WIDE * 4 * 64].fill(255);
            sender.send(picture).unwrap();
        }
        let encoded = AtomicUsize::new(0);
        let path = film(
            folder.path(),
            &pictures,
            &std::sync::mpsc::channel().0,
            total,
            &encoded,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(encoded.into_inner(), total);
        let bytes = std::fs::read(&path).unwrap();
        let mp4 =
            mp4::Mp4Reader::read_header(std::io::Cursor::new(&bytes), bytes.len() as u64).unwrap();
        assert_eq!(mp4.sample_count(1).unwrap(), total as u32);
        assert_eq!(mp4.duration().as_millis(), 1_200);
        let poster = crate::animation::poster(&bytes).unwrap();
        assert_eq!((poster.width, poster.height), (1080, 1920));
        let picture = poster.picture.expect("a frame decodes");
        // The decoder here reads every video's colours by the older standard,
        // so they are only near.
        let [r, g, b] = picture.get_pixel(picture.width() / 2, 4).0;
        assert!(r > 190 && g < 60 && b < 90, "{r} {g} {b}");
    }

    #[test]
    fn a_cancelled_film_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let (sender, pictures) = std::sync::mpsc::channel();
        drop(sender);
        let made = film(
            folder.path(),
            &pictures,
            &std::sync::mpsc::channel().0,
            5,
            &AtomicUsize::new(0),
            &AtomicBool::new(true),
        );
        assert!(made.is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
