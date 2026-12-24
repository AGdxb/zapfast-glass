//! Free, on-device speech recognition using whisper.cpp. No audio leaves the device.
//! Results stay in this account's memory; temporary PCM and text are removed on completion.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::backend::Waker;

#[derive(Clone)]
pub enum State {
    Running,
    Ready(Arc<str>),
    Failed(String),
}

#[derive(Default)]
pub struct Transcriber {
    states: Arc<Mutex<HashMap<PathBuf, State>>>,
}

// Even with several linked accounts, never load several models at once.
static ENGINE: Mutex<()> = Mutex::new(());

impl Transcriber {
    pub fn state(&self, path: &Path) -> Option<State> {
        self.states
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(path)
            .cloned()
    }

    #[cfg(any(test, feature = "demo"))]
    pub(crate) fn fixture(&mut self, path: PathBuf, state: State) {
        self.states
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(path, state);
    }

    pub fn busy(&self) -> bool {
        self.states
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .any(|state| matches!(state, State::Running))
    }

    pub fn start(&mut self, path: PathBuf, cache: PathBuf, waker: Waker) {
        if self.busy() || matches!(self.state(&path), Some(State::Ready(_))) {
            return;
        }
        {
            let mut states = self.states.lock().unwrap_or_else(|p| p.into_inner());
            // Bound session memory without saving private transcripts to disk.
            if states.len() >= 64 {
                states.clear();
            }
            states.insert(path.clone(), State::Running);
        }
        let states = Arc::downgrade(&self.states);
        let failed_path = path.clone();
        if std::thread::Builder::new()
            .name("audio-transcription".into())
            .spawn(move || {
                let result = transcribe(&path, &cache);
                if let Some(states) = states.upgrade() {
                    states.lock().unwrap_or_else(|p| p.into_inner()).insert(
                        path,
                        match result {
                            Ok(text) => State::Ready(text.into()),
                            Err(error) => State::Failed(error),
                        },
                    );
                }
                waker.wake();
            })
            .is_err()
        {
            self.states
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(
                    failed_path,
                    State::Failed("Could not start transcription. Try again.".into()),
                );
        }
    }
}

fn engine() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "whisper-cli.exe"
    } else {
        "whisper-cli"
    };
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        candidates.push(parent.join(name));
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|dir| dir.join(name)));
    }
    // Finder-launched macOS apps do not inherit Homebrew's PATH.
    #[cfg(target_os = "macos")]
    candidates.extend([
        PathBuf::from("/opt/homebrew/bin/whisper-cli"),
        PathBuf::from("/usr/local/bin/whisper-cli"),
    ]);
    candidates.into_iter().find(|path| path.is_file())
}

fn model() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("ZAPFAST_WHISPER_MODEL") {
        candidates.push(PathBuf::from(path));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        candidates.push(parent.join("models/ggml-base.bin"));
        candidates.push(parent.join("../Resources/transcription/ggml-base.bin"));
    }
    candidates.into_iter().find(|path| path.is_file())
}

fn transcribe(path: &Path, cache: &Path) -> Result<String, String> {
    let _guard = ENGINE
        .try_lock()
        .map_err(|_| "Another transcription is running. Try again when it finishes.".to_owned())?;
    let engine =
        engine().ok_or("Install the free whisper.cpp engine to transcribe audio offline.")?;
    let model = model()
        .ok_or("The offline speech model is missing. Reinstall the transcription-enabled app.")?;
    run(&engine, &model, path, cache)
}

fn run(engine: &Path, model: &Path, path: &Path, cache: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path)
        .map_err(|_| "Audio is unavailable. Download it again.")?
        .len();
    if size > 32 * 1024 * 1024 {
        return Err("This audio file is too large for local transcription (32 MB maximum).".into());
    }
    let samples = crate::audio::decode_file(path)
        .map_err(|_| "Could not decode this audio file.".to_owned())?;
    if samples.is_empty() {
        return Err("This audio file is empty.".into());
    }
    if samples.len() > 48_000 * 60 * 30 {
        return Err("Transcription supports audio up to 30 minutes long.".into());
    }
    std::fs::create_dir_all(cache).map_err(|_| "Could not prepare transcription storage.")?;
    let temp = tempfile::Builder::new()
        .prefix("transcription-")
        .tempdir_in(cache)
        .map_err(|_| "Could not prepare transcription storage.")?;
    let wav = temp.path().join("audio.wav");
    write_wav(&wav, &samples).map_err(|_| "Could not prepare the audio for transcription.")?;
    drop(samples);
    let output = temp.path().join("result");
    let mut command = Command::new(engine);
    command
        .arg("-m")
        .arg(model)
        .arg("-f")
        .arg(&wav)
        .args(["-l", "auto", "-t", "2", "-otxt", "-of"])
        .arg(&output)
        .args(["-np", "-nt"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .spawn()
        .map_err(|_| "Could not start the offline speech engine.")?;
    let deadline = Instant::now() + Duration::from_secs(15 * 60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => {
                return Err("Transcription failed. Try again with a shorter audio message.".into());
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Transcription took too long. Try a shorter audio message.".into());
            }
        }
    }
    let text = std::fs::read_to_string(output.with_extension("txt"))
        .map_err(|_| "The speech engine returned no transcript.")?;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        Err("No speech was detected.".into())
    } else {
        Ok(text)
    }
}

/// Downsample the existing 48 kHz mono decoder output to 16 kHz PCM for Whisper.
fn write_wav(path: &Path, samples: &[f32]) -> std::io::Result<()> {
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let length = (samples.len().div_ceil(3) * 2) as u32;
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + length).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&16_000u32.to_le_bytes())?;
    file.write_all(&32_000u32.to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&length.to_le_bytes())?;
    for frame in samples.chunks(3) {
        let sample = frame.iter().sum::<f32>() / frame.len() as f32;
        file.write_all(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
    }
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_resamples_to_sixteen_khz_and_clamps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.wav");
        write_wav(&path, &[2.0, 2.0, 2.0, -2.0, -2.0, -2.0, 0.0]).unwrap();
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
            16_000
        );
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 6);
        assert_eq!(bytes.len(), 50);
        assert_eq!(i16::from_le_bytes(bytes[44..46].try_into().unwrap()), 32767);
        assert_eq!(
            i16::from_le_bytes(bytes[46..48].try_into().unwrap()),
            -32767
        );
    }

    #[test]
    fn accounts_do_not_share_transcripts() {
        let first = Transcriber::default();
        let second = Transcriber::default();
        let path = PathBuf::from("same-message.ogg");
        first
            .states
            .lock()
            .unwrap()
            .insert(path.clone(), State::Ready("Private test".into()));
        assert!(matches!(first.state(&path), Some(State::Ready(_))));
        assert!(second.state(&path).is_none());
    }

    #[test]
    #[cfg(unix)]
    fn failed_engine_removes_temporary_audio() {
        let source = tempfile::tempdir().unwrap();
        let fixture = source.path().join("test.wav");
        write_wav(&fixture, &vec![0.0; 48_000]).unwrap();
        let cache = tempfile::tempdir().unwrap();
        assert!(
            run(
                Path::new("/usr/bin/false"),
                Path::new("unused-model"),
                &fixture,
                cache.path()
            )
            .is_err()
        );
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0);
    }

    #[test]
    fn repeated_click_does_not_start_another_job() {
        let mut transcriber = Transcriber::default();
        let path = PathBuf::from("same-message.ogg");
        transcriber.fixture(path.clone(), State::Running);
        transcriber.start(path.clone(), PathBuf::from("unused"), Waker::default());
        assert!(matches!(transcriber.state(&path), Some(State::Running)));
        assert_eq!(transcriber.states.lock().unwrap().len(), 1);
    }

    #[test]
    #[ignore = "requires whisper.cpp, ZAPFAST_WHISPER_MODEL and synthetic ZAPFAST_TRANSCRIPTION_FIXTURE"]
    fn real_engine_transcribes_synthetic_audio_and_cleans_temporary_files() {
        let cache = tempfile::tempdir().unwrap();
        let fixture = PathBuf::from(std::env::var_os("ZAPFAST_TRANSCRIPTION_FIXTURE").unwrap());
        let text = transcribe(&fixture, cache.path()).unwrap();
        assert!(
            text.to_lowercase().contains("transcription"),
            "synthetic transcript did not match"
        );
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0);
    }
}
