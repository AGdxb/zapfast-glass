//! The second copy of the app that turns one voice message into text.
//!
//! `zapfast --speech-helper` reads one [`Request`] as JSON from its standard
//! input, answers with one [`Answer`] on its standard output, and ends. It
//! opens no window, no archive and no connection, and knows nothing of chats:
//! it reads the audio file it is given, and the model.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use transcribe_cpp::{Model, RunOptions, SessionOptions};

use super::Failure;

/// The one argument that makes this executable the helper.
pub const FLAG: &str = "--speech-helper";

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub model: PathBuf,
    pub language: Option<String>,
    pub audio: PathBuf,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Text(String),
    Failed(Failure),
}

/// Runs the helper when this process was started as one, and says so. Call
/// it before anything else.
pub fn intercept() -> bool {
    if std::env::args_os().nth(1).is_none_or(|flag| flag != FLAG) {
        return false;
    }
    let answer = match serde_json::from_reader(std::io::stdin().lock()) {
        Ok(request) => transcribe(&request).map_or_else(Answer::Failed, Answer::Text),
        Err(_) => Answer::Failed(Failure::Engine),
    };
    // Nobody listens any more when the app has quit meanwhile.
    let _ = serde_json::to_writer(std::io::stdout().lock(), &answer);
    true
}

/// The rate every model here hears at.
const ENGINE_RATE: usize = 16_000;
/// Threads for what the graphics chip does not do, or for everything where
/// there is none. More would take the computer from whoever is using it.
const THREADS: i32 = 4;

pub(super) fn transcribe(request: &Request) -> Result<String, Failure> {
    let samples = crate::audio::decode_file(&request.audio).map_err(|_| Failure::Audio)?;
    let speech = to_engine_rate(&samples);
    drop(samples);
    // Less than a tenth of a second holds no word.
    if speech.len() < ENGINE_RATE / 10 {
        return Err(Failure::Silent);
    }
    let engine = |_| Failure::Engine;
    let model = Model::load(&request.model).map_err(engine)?;
    let mut session = model
        .session_with(&SessionOptions {
            n_threads: THREADS,
            ..Default::default()
        })
        .map_err(engine)?;
    let options = RunOptions {
        language: request.language.clone(),
        ..Default::default()
    };
    let mut text = String::new();
    for piece in pieces(&speech) {
        let heard = session.run(piece, &options).map_err(engine)?;
        for word in heard.text.split_whitespace() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(word);
        }
    }
    if text.is_empty() {
        return Err(Failure::Silent);
    }
    Ok(text)
}

/// Brings the decoder's 48 kHz down to the engine's 16 kHz. What lies above
/// 8 kHz is filtered out first: dropping samples alone would fold it back
/// over the speech as noise.
pub(super) fn to_engine_rate(samples: &[f32]) -> Vec<f32> {
    const STEP: usize = crate::voice::RATE as usize / ENGINE_RATE;
    const TAPS: usize = 63;
    /// Where the filter closes, as a share of the 48 kHz.
    const CUTOFF: f32 = 7_000.0 / crate::voice::RATE as f32;
    let middle = (TAPS / 2) as f32;
    let mut kernel = [0.0_f32; TAPS];
    for (index, weight) in kernel.iter_mut().enumerate() {
        let at = index as f32 - middle;
        let sinc = if at == 0.0 {
            2.0 * CUTOFF
        } else {
            (std::f32::consts::TAU * CUTOFF * at).sin() / (std::f32::consts::PI * at)
        };
        let window = 0.54 - 0.46 * (std::f32::consts::TAU * index as f32 / (TAPS - 1) as f32).cos();
        *weight = sinc * window;
    }
    let sum: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|weight| *weight /= sum);
    (0..samples.len() / STEP)
        .map(|index| {
            let centre = index * STEP;
            if centre >= TAPS / 2 && centre + TAPS / 2 < samples.len() {
                let around = &samples[centre - TAPS / 2..=centre + TAPS / 2];
                around.iter().zip(&kernel).map(|(a, b)| a * b).sum()
            } else {
                // The clip's two ends, with silence beyond them.
                (0..TAPS)
                    .filter_map(|tap| {
                        let at = (centre + tap).checked_sub(TAPS / 2)?;
                        Some(samples.get(at)? * kernel[tap])
                    })
                    .sum()
            }
        })
        .collect()
}

/// The longest stretch heard in one go: the engine's memory grows with it.
const LONGEST: usize = 120 * ENGINE_RATE;
/// How far back from there a pause is looked for.
const SEARCH: usize = 20 * ENGINE_RATE;
/// How long a pause is.
const PAUSE: usize = ENGINE_RATE / 5;

/// Cuts long speech where it is quietest, so no word is split.
pub(super) fn pieces(speech: &[f32]) -> Vec<&[f32]> {
    let mut pieces = Vec::new();
    let mut rest = speech;
    // A tail too short to understand alone stays with what came before.
    while rest.len() > LONGEST + SEARCH {
        let loudness = |from: usize| -> f32 {
            rest[from..from + PAUSE]
                .iter()
                .map(|sample| sample * sample)
                .sum()
        };
        let quietest = (LONGEST - SEARCH..LONGEST - PAUSE)
            .step_by(PAUSE / 4)
            .min_by(|a, b| loudness(*a).total_cmp(&loudness(*b)))
            .map_or(LONGEST, |from| from + PAUSE / 2);
        let (piece, later) = rest.split_at(quietest);
        pieces.push(piece);
        rest = later;
    }
    pieces.push(rest);
    pieces
}
