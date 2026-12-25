//! Custom: voice messages as text, worked out on this computer.
//!
//! No audio and no text leaves it, unless somebody has chosen Groq in the
//! settings instead (see [`groq`]). The recognition itself runs in a
//! short-lived second copy of the app's own executable (see [`helper`]), for
//! one message at a time: a speech model takes a few hundred megabytes while
//! it works, and only the end of a process gives all of them back. Nothing
//! but the model is ever written to disk; transcripts live in memory until
//! the app quits.
//!
//! The model is downloaded once, after the reader agrees to it, from a pinned
//! revision on Hugging Face and checked against the hash recorded here. A
//! copy another app already keeps in the shared Hugging Face folder is used
//! where it lies.

mod groq;
pub mod helper;

pub use groq::{Key, KeyState};

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::backend::Waker;

/// The speech models on offer: both about half a gigabyte, and light enough
/// for a computer with 8 GB of memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeechModel {
    /// NVIDIA Parakeet: English only, and the best at it.
    #[default]
    Parakeet,
    /// NVIDIA Nemotron: some thirty languages, Hindi and Arabic among them,
    /// told apart by itself.
    Nemotron,
}

/// One file a model comes in.
struct ModelFile {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

impl SpeechModel {
    pub const ALL: [Self; 2] = [Self::Parakeet, Self::Nemotron];

    pub fn name(self) -> &'static str {
        match self {
            Self::Parakeet => "Parakeet",
            Self::Nemotron => "Nemotron",
        }
    }

    /// How much there is to download.
    pub fn download_bytes(self) -> u64 {
        self.files()[0].bytes
    }

    fn repository(self) -> &'static str {
        match self {
            Self::Parakeet => "parakeet-unified-en-0.6b-gguf",
            Self::Nemotron => "nemotron-3.5-asr-streaming-0.6b-gguf",
        }
    }

    fn revision(self) -> &'static str {
        match self {
            Self::Parakeet => "843b1b175ace04f5a89d379c79e2518c0d065b25",
            Self::Nemotron => "53ce288f69326b415aeef030cfcb02a08a8096dd",
        }
    }

    /// The language the engine is told: Parakeet knows only the one.
    fn language(self) -> Option<&'static str> {
        match self {
            Self::Parakeet => None,
            Self::Nemotron => Some("auto"),
        }
    }

    /// The files this model is used from. The first is the one downloaded;
    /// the other is a larger one other apps prefer.
    fn files(self) -> &'static [ModelFile] {
        match self {
            Self::Parakeet => &[
                ModelFile {
                    name: "parakeet-unified-en-0.6b-Q4_K_M.gguf",
                    bytes: 477_274_496,
                    sha256: "a8bf3de2b393bd14ead5a858c3748d5e3b07a20fdeabdd3b498fba4f463fa929",
                },
                ModelFile {
                    name: "parakeet-unified-en-0.6b-Q8_0.gguf",
                    bytes: 731_357_568,
                    sha256: "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795",
                },
            ],
            Self::Nemotron => &[
                ModelFile {
                    name: "nemotron-3.5-asr-streaming-0.6b-Q4_K_M.gguf",
                    bytes: 495_831_520,
                    sha256: "41c99fa5fb6f3d35f68e79adc3e755eca2232a8d921178bd647b71194792b8fd",
                },
                ModelFile {
                    name: "nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf",
                    bytes: 751_094_240,
                    sha256: "b94545b313b3223fda7b2857a52681da813935c2127643d1e9ff0c23d988089c",
                },
            ],
        }
    }

    fn url(self) -> String {
        format!(
            "https://huggingface.co/handy-computer/{}/resolve/{}/{}",
            self.repository(),
            self.revision(),
            self.files()[0].name
        )
    }
}

/// Why there is no transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    /// The audio file is gone, or in a format the player cannot read either.
    Audio,
    /// The model heard no words.
    Silent,
    /// The speech engine failed, crashed or never finished.
    Engine,
    /// The download broke off; trying again carries on from there.
    Download,
    /// The model could not be saved.
    Disk,
    /// There is no key for Groq, or Groq does not accept it.
    Key,
    /// The system keyring did not give the key up.
    Keyring,
    /// More than Groq takes at once.
    TooLarge,
    /// Not a format Groq reads.
    Format,
    /// Groq's limit for now is used up.
    Quota,
    /// Groq could not be reached, or could not answer.
    Online,
}

impl Failure {
    /// The reason as English source text for the interface to translate.
    pub fn text(self) -> &'static str {
        match self {
            Self::Audio => "This audio could not be read.",
            Self::Key => "Groq needs a valid key. Add yours in Settings > Chats.",
            Self::Keyring => "Your system keyring did not give up the Groq key.",
            Self::TooLarge => "This is too long for Groq, which takes 25 MB.",
            Self::Format => "Groq cannot read this kind of audio.",
            Self::Quota => "Your free limit at Groq is used up for now. Try again later.",
            Self::Online => "Groq could not be reached.",
            Self::Silent => "No speech was heard.",
            Self::Engine => "This could not be turned into text.",
            Self::Download => "The speech model could not be downloaded.",
            Self::Disk => "The speech model could not be saved. Is the disk full?",
        }
    }
}

/// Where one message's transcript stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The model is not on this computer: the reader decides.
    Offer,
    /// Asked for: in the queue, being worked on, or waiting for the model
    /// (see [`Speech::downloading`]).
    Waiting,
    Ready(Arc<str>),
    Failed(Failure),
}

/// The transcripts kept before the finished ones are dropped.
const KEPT: usize = 256;

#[derive(Default)]
struct Table {
    rows: HashMap<PathBuf, (SpeechModel, State)>,
    download: Option<(SpeechModel, u8)>,
    /// Whether each model's own download is on the disk, once looked at.
    downloaded: HashMap<SpeechModel, bool>,
}

struct Shared {
    /// Where this app keeps the models it downloads.
    folder: PathBuf,
    /// The folder Hugging Face's tools share between apps.
    commons: Option<PathBuf>,
    /// The program that does the listening; `None` is this one.
    program: Option<PathBuf>,
    table: Mutex<Table>,
    /// Ends the download that is running.
    stop: AtomicBool,
    helper: Mutex<Option<Child>>,
}

impl Shared {
    fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn helper(&self) -> MutexGuard<'_, Option<Child>> {
        self.helper.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn own_file(&self, model: SpeechModel) -> PathBuf {
        self.folder.join(model.files()[0].name)
    }

    /// Whether `model` still has a message waiting for it.
    fn wanted(&self, model: SpeechModel) -> bool {
        self.table()
            .rows
            .values()
            .any(|(of, state)| *of == model && *state == State::Waiting)
    }
}

struct Job {
    audio: PathBuf,
    model: SpeechModel,
    online: bool,
    /// The reader agreed to the download.
    download: bool,
    waker: Waker,
}

/// Every transcript of this run, and the queue that makes them.
pub struct Speech {
    shared: Arc<Shared>,
    queue: Option<mpsc::Sender<Job>>,
    /// The key for Groq, while somebody changes it.
    pub key: groq::Editor,
    /// Whether Groq does it.
    pub online: bool,
}

impl Speech {
    pub fn new(folder: PathBuf) -> Self {
        let commons =
            directories::BaseDirs::new().map(|dirs| dirs.home_dir().join(".cache/huggingface/hub"));
        Self::with(folder, commons, None)
    }

    fn with(folder: PathBuf, commons: Option<PathBuf>, program: Option<PathBuf>) -> Self {
        Self {
            shared: Arc::new(Shared {
                folder,
                commons,
                program,
                table: Mutex::default(),
                stop: AtomicBool::new(false),
                helper: Mutex::new(None),
            }),
            queue: None,
            online: false,
            key: groq::Editor::default(),
        }
    }

    /// Has Groq do it from now on, or this computer. Whatever waits is
    /// dropped with all there was: what somebody wanted worked out here must
    /// never be sent because they changed their mind.
    pub fn set_online(&mut self, online: bool) {
        if online == self.online {
            return;
        }
        self.shutdown();
        *self = Self {
            key: std::mem::take(&mut self.key),
            online,
            ..Self::new(self.shared.folder.clone())
        };
    }

    /// Where `audio` stands with `model`; `None` when nobody asked.
    pub fn state(&self, audio: &Path, model: SpeechModel) -> Option<State> {
        let table = self.shared.table();
        let (of, state) = table.rows.get(audio)?;
        (*of == model).then(|| state.clone())
    }

    /// How much of `model` has arrived, in percent, while it downloads.
    pub fn downloading(&self, model: SpeechModel) -> Option<u8> {
        let table = self.shared.table();
        table
            .download
            .filter(|(of, _)| *of == model)
            .map(|(_, percent)| percent)
    }

    /// Whether this app's own download of `model` takes space here.
    pub fn downloaded(&self, model: SpeechModel) -> bool {
        let file = self.shared.own_file(model);
        *self
            .shared
            .table()
            .downloaded
            .entry(model)
            .or_insert_with(|| holds(&file, &model.files()[0]))
    }

    /// Asks for the text of `audio`. `download` says that the reader agreed
    /// to fetch the model if it is missing; otherwise they are asked.
    pub fn ask(&mut self, audio: PathBuf, model: SpeechModel, download: bool, waker: &Waker) {
        {
            let mut table = self.shared.table();
            if let Some((of, State::Waiting | State::Ready(_))) = table.rows.get(&audio)
                && *of == model
            {
                return;
            }
            if table.rows.len() >= KEPT {
                table
                    .rows
                    .retain(|_, (_, state)| matches!(state, State::Waiting));
            }
            table.rows.insert(audio.clone(), (model, State::Waiting));
        }
        let job = Job {
            online: self.online,
            audio,
            model,
            download,
            waker: waker.clone(),
        };
        let audio = job.audio.clone();
        if self.queue().is_none_or(|queue| queue.send(job).is_err()) {
            self.queue = None;
            self.shared
                .table()
                .rows
                .insert(audio, (model, State::Failed(Failure::Engine)));
        }
    }

    /// The queue's sender, starting the thread behind it the first time.
    fn queue(&mut self) -> Option<&mpsc::Sender<Job>> {
        if self.queue.is_none() {
            let (sender, jobs) = mpsc::channel::<Job>();
            let shared = Arc::clone(&self.shared);
            std::thread::Builder::new()
                .name("speech".into())
                .spawn(move || {
                    let mut trusted = HashMap::new();
                    for job in jobs {
                        work(&shared, &job, &mut trusted);
                        job.waker.wake();
                    }
                })
                .ok()?;
            self.queue = Some(sender);
        }
        self.queue.as_ref()
    }

    /// Takes back an offer, a failure, or a request still waiting. A download
    /// nothing waits for any more stops, and carries on another time.
    pub fn dismiss(&mut self, audio: &Path) {
        let mut table = self.shared.table();
        if matches!(table.rows.get(audio), Some((_, State::Ready(_)))) {
            return;
        }
        table.rows.remove(audio);
        let download = table.download;
        drop(table);
        if let Some((model, _)) = download
            && !self.shared.wanted(model)
        {
            self.shared.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Deletes this app's own download of `model`, never another app's copy.
    pub fn delete(&mut self, model: SpeechModel) -> std::io::Result<()> {
        let file = self.shared.own_file(model);
        self.shared.table().downloaded.remove(&model);
        let _ = std::fs::remove_file(partial(&file));
        match std::fs::remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Ends whatever is running: the app quits.
    pub fn shutdown(&mut self) {
        self.queue = None;
        self.shared.table().rows.clear();
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(helper) = self.shared.helper().as_mut() {
            let _ = helper.kill();
        }
    }

    /// Files a state as if it had been worked out.
    #[cfg(any(test, feature = "demo"))]
    pub fn fixture(&mut self, audio: PathBuf, model: SpeechModel, state: State) {
        self.shared.table().rows.insert(audio, (model, state));
    }

    /// Shows a download that is not running.
    #[cfg(any(test, feature = "demo"))]
    pub fn download_fixture(&mut self, model: SpeechModel, percent: u8) {
        self.shared.table().download = Some((model, percent));
    }
}

/// Takes one request to its end and files the result.
fn work(shared: &Shared, job: &Job, trusted: &mut HashMap<PathBuf, bool>) {
    let waiting = |shared: &Shared| {
        matches!(
            shared.table().rows.get(&job.audio),
            Some((of, State::Waiting)) if *of == job.model
        )
    };
    // Dismissed while it was in the queue.
    if !waiting(shared) {
        return;
    }
    if job.online {
        let state = match groq::transcribe(&job.audio, || waiting(shared)) {
            Ok(text) => State::Ready(text.into()),
            Err(reason) => State::Failed(reason),
        };
        if let Some((_, row @ State::Waiting)) = shared.table().rows.get_mut(&job.audio) {
            *row = state;
        }
        return;
    }
    let file = match locate(shared, job.model, trusted) {
        Some(file) => Ok(Some(file)),
        None if job.download => download(shared, job.model, &job.waker),
        None => Ok(None),
    };
    let state = match file {
        Ok(Some(file)) => match listen(shared, &file, job) {
            Ok(text) => State::Ready(text.into()),
            Err(failure) => State::Failed(failure),
        },
        Ok(None) => State::Offer,
        Err(failure) => State::Failed(failure),
    };
    if waiting(shared) {
        shared
            .table()
            .rows
            .insert(job.audio.clone(), (job.model, state));
    }
}

/// Whether `path` is there with the size `file` should have.
fn holds(path: &Path, file: &ModelFile) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == file.bytes)
}

/// Whether the content of `path` is what `file` should be.
fn genuine(path: &Path, file: &ModelFile) -> bool {
    let hash = || -> std::io::Result<String> {
        let mut source = std::fs::File::open(path)?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0; 1 << 20];
        loop {
            match source.read(&mut buffer)? {
                0 => break,
                count => hash.update(&buffer[..count]),
            }
        }
        Ok(hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    };
    hash().is_ok_and(|hash| hash == file.sha256)
}

/// The model's file: our own download, checked when it arrived, or a copy in
/// the shared Hugging Face folder, checked here once in each run.
fn locate(
    shared: &Shared,
    model: SpeechModel,
    trusted: &mut HashMap<PathBuf, bool>,
) -> Option<PathBuf> {
    let own = shared.own_file(model);
    if holds(&own, &model.files()[0]) {
        return Some(own);
    }
    let snapshots = shared
        .commons
        .as_ref()?
        .join(format!("models--handy-computer--{}", model.repository()))
        .join("snapshots");
    let snapshots: Vec<PathBuf> = std::fs::read_dir(snapshots)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    model.files().iter().find_map(|file| {
        snapshots
            .iter()
            .map(|snapshot| snapshot.join(file.name))
            .find(|path| {
                holds(path, file)
                    && *trusted
                        .entry(path.clone())
                        .or_insert_with(|| genuine(path, file))
            })
    })
}

fn partial(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// How much is asked for at a time. Each piece has its own deadline, so a
/// connection that dies without a word cannot hold the queue up for good, and
/// one that breaks costs no more than a piece.
const PIECE: u64 = 16 << 20;
const PIECE_TIME: Duration = Duration::from_secs(5 * 60);
const PIECE_TRIES: u32 = 4;

/// Fetches the model. `Ok(None)` when the reader took it back meanwhile.
fn download(
    shared: &Shared,
    model: SpeechModel,
    waker: &Waker,
) -> Result<Option<PathBuf>, Failure> {
    shared.stop.store(false, Ordering::Relaxed);
    let result = fetch(shared, model, &model.files()[0], &model.url(), waker);
    let mut table = shared.table();
    table.download = None;
    table.downloaded.remove(&model);
    result
}

fn fetch(
    shared: &Shared,
    model: SpeechModel,
    wanted: &ModelFile,
    url: &str,
    waker: &Waker,
) -> Result<Option<PathBuf>, Failure> {
    let disk = |error: std::io::Error| {
        log::warn!("could not save the speech model: {error}");
        Failure::Disk
    };
    let file = shared.folder.join(wanted.name);
    std::fs::create_dir_all(&shared.folder).map_err(disk)?;
    let part = partial(&file);
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&part)
        .map_err(disk)?;
    // Whatever an earlier attempt left; the hash at the end covers it too.
    let mut have = out.metadata().map_err(disk)?.len();
    if have > wanted.bytes {
        have = 0;
    }
    let mut tries = 0;
    while have < wanted.bytes {
        let mut told = u8::MAX;
        let mut progress = |bytes: u64| {
            let percent = (bytes * 100 / wanted.bytes) as u8;
            if percent != told {
                told = percent;
                shared.table().download = Some((model, percent));
                waker.wake();
            }
            shared.stop.load(Ordering::Relaxed)
        };
        if progress(have) {
            return Ok(None);
        }
        out.set_len(have).map_err(disk)?;
        out.seek(SeekFrom::Start(have)).map_err(disk)?;
        let end = (have + PIECE).min(wanted.bytes);
        match fetch_piece(url, have, end, &mut out, &mut progress) {
            Ok(true) => {
                have = end;
                tries = 0;
            }
            Ok(false) => return Ok(None),
            Err(PieceError::Disk(error)) => return Err(disk(error)),
            Err(PieceError::Network(error)) => {
                tries += 1;
                log::info!("a piece of the speech model did not arrive: {error}");
                if tries == PIECE_TRIES {
                    return Err(Failure::Download);
                }
                std::thread::sleep(Duration::from_secs(u64::from(tries)));
            }
        }
    }
    out.sync_all().map_err(disk)?;
    drop(out);
    if !genuine(&part, wanted) {
        log::warn!("the speech model arrived damaged and was thrown away");
        let _ = std::fs::remove_file(&part);
        return Err(Failure::Download);
    }
    std::fs::rename(&part, &file).map_err(disk)?;
    Ok(Some(file))
}

enum PieceError {
    Network(String),
    Disk(std::io::Error),
}

/// Appends the bytes from `start` up to `end` to `out`. `progress` hears how
/// far it is and answers whether to stop, which gives `Ok(false)`.
fn fetch_piece(
    url: &str,
    start: u64,
    end: u64,
    out: &mut std::fs::File,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<bool, PieceError> {
    let network = |error: &dyn std::fmt::Display| PieceError::Network(error.to_string());
    crate::proxy::https_ready();
    let mut response = crate::proxy::agent()
        .get(url)
        .config()
        .timeout_global(Some(PIECE_TIME))
        .build()
        .header("Range", format!("bytes={start}-{}", end - 1))
        .call()
        .map_err(|error| network(&error))?;
    if response.status().as_u16() != 206 {
        return Err(PieceError::Network(format!(
            "the server answered {} to a request for a part",
            response.status()
        )));
    }
    let mut body = response.body_mut().as_reader();
    let mut buffer = vec![0; 1 << 16];
    let mut at = start;
    while at < end {
        let room = buffer.len().min((end - at) as usize);
        let count = body
            .read(&mut buffer[..room])
            .map_err(|error| network(&error))?;
        if count == 0 {
            return Err(PieceError::Network("the connection closed early".into()));
        }
        out.write_all(&buffer[..count]).map_err(PieceError::Disk)?;
        at += count as u64;
        if progress(at) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The longest a helper may take. An hour of audio, the most the player
/// decodes, takes a slow computer a few minutes.
const HELPER_TIME: Duration = Duration::from_secs(20 * 60);

/// Has a helper turn one message into text.
fn listen(shared: &Shared, model: &Path, job: &Job) -> Result<String, Failure> {
    let request = serde_json::to_vec(&helper::Request {
        model: model.to_owned(),
        language: job.model.language().map(str::to_owned),
        audio: job.audio.clone(),
    })
    .map_err(|_| Failure::Audio)?;
    let answer = run_helper(shared, &request).map_err(|error| {
        log::warn!("the speech helper failed: {error}");
        Failure::Engine
    })?;
    match serde_json::from_slice(&answer) {
        Ok(helper::Answer::Text(text)) => Ok(text),
        Ok(helper::Answer::Failed(failure)) => Err(failure),
        Err(_) => {
            log::warn!("the speech helper ended without an answer");
            Err(Failure::Engine)
        }
    }
}

fn run_helper(shared: &Shared, request: &[u8]) -> std::io::Result<Vec<u8>> {
    let program = match &shared.program {
        Some(program) => program.clone(),
        None => std::env::current_exe()?,
    };
    let mut command = Command::new(program);
    command
        .arg(helper::FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn()?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    *shared.helper() = Some(child);
    // What it is to do goes over the pipe: a command line is there for every
    // process of this user to read, and the audio's path names its message.
    let sent = stdin.map_or(Ok(()), |mut stdin| stdin.write_all(request));
    let answer = std::thread::spawn(move || {
        let mut answer = Vec::new();
        if let Some(mut stdout) = stdout {
            let _ = stdout.read_to_end(&mut answer);
        }
        answer
    });
    let deadline = Instant::now() + HELPER_TIME;
    loop {
        let mut helper = shared.helper();
        let Some(child) = helper.as_mut() else {
            break;
        };
        if child.try_wait()?.is_some() {
            *helper = None;
            break;
        }
        if sent.is_err() || Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            *helper = None;
            break;
        }
        drop(helper);
        std::thread::sleep(Duration::from_millis(15));
    }
    sent?;
    Ok(answer.join().unwrap_or_default())
}

#[cfg(test)]
mod tests;
