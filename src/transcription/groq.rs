//! Custom: voice messages as text from Groq, for whoever would rather send
//! them there than keep a model. Only what the reader asks to have
//! transcribed goes, under a name that says nothing; the key lives in the
//! system keyring and never in the settings or the log.
//!
//! By @shauryajmathur.

use std::io::Read;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use zeroize::Zeroizing;

use super::Failure;
use crate::backend::Waker;

const API: &str = "https://api.groq.com/openai/v1";
/// What the free plan takes.
const LIMIT: u64 = 25_000_000;

/// Somebody's API key, which nothing prints.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Key(Zeroizing<String>);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(..)")
    }
}

impl Deref for Key {
    type Target = String;
    fn deref(&self) -> &String {
        &self.0
    }
}

impl DerefMut for Key {
    fn deref_mut(&mut self) -> &mut String {
        &mut self.0
    }
}

impl Key {
    fn valid(&self) -> bool {
        self.starts_with("gsk_")
            && (16..=256).contains(&self.len())
            && self.bytes().all(|byte| byte.is_ascii_graphic())
    }
}

/// How saving or removing a key went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyState {
    #[default]
    Idle,
    Checking,
    Saved,
    /// Groq could not be asked whether it is right.
    SavedUnchecked,
    Removed,
    /// It does not look like a key.
    Malformed,
    /// Groq does not know it.
    Refused,
    /// The system keyring would not have it, or give it up.
    Keyring,
}

impl KeyState {
    pub fn text(self) -> Option<&'static str> {
        Some(match self {
            Self::Idle | Self::Saved => return None,
            Self::Checking => "Checking the key with Groq…",
            Self::SavedUnchecked => "Groq could not be reached to check it.",
            Self::Removed => "The key is removed.",
            Self::Malformed => "That is no Groq key. They begin with gsk_.",
            Self::Refused => "Groq does not accept this key.",
            Self::Keyring => "Your system keyring did not allow it.",
        })
    }

    pub fn is_problem(self) -> bool {
        matches!(self, Self::Malformed | Self::Refused | Self::Keyring)
    }
}

/// The key being typed in, and what became of the last one.
#[derive(Default)]
pub struct Editor {
    pub input: Key,
    pub state: KeyState,
    pending: Option<Receiver<KeyState>>,
}

impl Editor {
    /// Checks `key` with Groq and saves it, or removes the one there is.
    pub fn set(&mut self, key: Option<Key>, waker: &Waker) {
        if self.pending.is_some() {
            return;
        }
        let key = key.map(|key| Key(Zeroizing::new(key.trim().to_owned())));
        if key.as_ref().is_some_and(|key| !key.valid()) {
            self.state = KeyState::Malformed;
            return;
        }
        let (sender, pending) = channel();
        let waker = waker.clone();
        let started = std::thread::Builder::new()
            .name("groq-key".into())
            .spawn(move || {
                let state = match key {
                    Some(key) => save(&key, &format!("{API}/models")),
                    None => forget(),
                };
                let _ = sender.send(state);
                waker.wake();
            });
        if started.is_ok() {
            self.pending = Some(pending);
            self.state = KeyState::Checking;
        }
    }

    /// Whether the keyring has a key now, if that has just changed.
    pub fn poll(&mut self) -> Option<bool> {
        self.state = match self.pending.as_ref()?.try_recv() {
            Ok(state) => state,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => KeyState::Keyring,
        };
        self.pending = None;
        match self.state {
            KeyState::Saved | KeyState::SavedUnchecked => Some(true),
            KeyState::Removed => Some(false),
            _ => None,
        }
    }
}

fn credential() -> Option<keyring_core::Entry> {
    crate::archive::platform_store()
        .ok()?
        .build("rocks.zapfast.ZapFast.Groq", "transcription", None)
        .ok()
}

fn save(key: &Key, models: &str) -> KeyState {
    let known = accepted(key, models);
    if known == Some(false) {
        return KeyState::Refused;
    }
    match credential().map(|entry| entry.set_password(key)) {
        Some(Ok(())) if known.is_some() => KeyState::Saved,
        Some(Ok(())) => KeyState::SavedUnchecked,
        _ => KeyState::Keyring,
    }
}

fn forget() -> KeyState {
    match credential().map(|entry| entry.delete_credential()) {
        Some(Ok(()) | Err(keyring_core::Error::NoEntry)) => KeyState::Removed,
        _ => KeyState::Keyring,
    }
}

/// Whether Groq knows the key; `None` when it could not be asked.
fn accepted(key: &Key, models: &str) -> Option<bool> {
    let answer = client()?
        .get(models)
        .bearer_auth(key.as_str())
        .send()
        .ok()?;
    match answer.status().as_u16() {
        200 => Some(true),
        401 | 403 => Some(false),
        _ => None,
    }
}

fn client() -> Option<reqwest::blocking::Client> {
    crate::proxy::https_ready();
    let mut builder = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(120));
    if let Some(proxy) = crate::proxy::reqwest_proxy() {
        builder = builder.proxy(proxy);
    }
    builder.build().ok()
}

/// The text of the audio file at `path`. `wanted` is asked once more before
/// anything leaves the computer.
pub(super) fn transcribe(path: &Path, wanted: impl Fn() -> bool) -> Result<String, Failure> {
    let audio = std::fs::File::open(path).map_err(|_| Failure::Audio)?;
    let meta = audio.metadata().map_err(|_| Failure::Audio)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(Failure::Audio);
    }
    if meta.len() > LIMIT {
        return Err(Failure::TooLarge);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    audio
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Audio)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Failure::TooLarge);
    }
    let format = format_of(&bytes).ok_or(Failure::Format)?;
    let key = credential().ok_or(Failure::Keyring)?.get_password();
    let key = Key(Zeroizing::new(key.map_err(|error| match error {
        keyring_core::Error::NoEntry => Failure::Key,
        _ => Failure::Keyring,
    })?));
    if !key.valid() {
        return Err(Failure::Key);
    }
    let client = client().ok_or(Failure::Online)?;
    if !wanted() {
        return Err(Failure::Online);
    }
    let request = client.post(format!("{API}/audio/transcriptions"));
    upload(request, &key, format, &bytes)
}

fn format_of(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"OggS") {
        Some("ogg")
    } else if bytes.get(4..8) == Some(b"ftyp") {
        Some("m4a")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        Some("wav")
    } else if bytes.starts_with(b"fLaC") {
        Some("flac")
    } else if bytes.starts_with(b"ID3") || matches!(bytes,[0xff,b,..] if b & 0xe0 == 0xe0) {
        Some("mp3")
    } else if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        Some("webm")
    } else {
        None
    }
}

fn upload(
    request: reqwest::blocking::RequestBuilder,
    key: &str,
    format: &str,
    audio: &[u8],
) -> Result<String, Failure> {
    let boundary = format!("ZapFast{:032x}", rand::random::<u128>());
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nwhisper-large-v3-turbo\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.{format}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    ).into_bytes();
    body.extend_from_slice(audio);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let response = request
        .bearer_auth(key)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .map_err(|_| Failure::Online)?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => return Err(Failure::Key),
        413 => return Err(Failure::TooLarge),
        400 | 415 | 422 => return Err(Failure::Format),
        429 => return Err(Failure::Quota),
        _ => return Err(Failure::Online),
    }
    #[derive(serde::Deserialize)]
    struct Transcript {
        text: String,
    }
    let answer: Transcript =
        serde_json::from_reader(response.take(1_048_576)).map_err(|_| Failure::Online)?;
    let text = answer.text.trim();
    if text.is_empty() {
        Err(Failure::Silent)
    } else {
        Ok(text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn fake(status: u16, body: &'static str) -> Result<String, Failure> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/openai/v1/audio/transcriptions",
            listener.local_addr().unwrap()
        );
        let server = std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&mut peer);
            let mut header = String::new();
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                header.push_str(&line);
            }
            let header = header.to_ascii_lowercase();
            assert!(header.starts_with("post /openai/v1/audio/transcriptions"));
            assert!(header.contains("authorization: bearer mock-credential"));
            let len = header
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut request = vec![0; len];
            reader.read_exact(&mut request).unwrap();
            let request = String::from_utf8(request).unwrap();
            assert!(request.contains("whisper-large-v3-turbo"));
            assert!(request.contains("filename=\"audio.ogg\""));
            assert!(request.contains("\r\n\r\nOggSfixture\r\n"));
            assert!(!request.contains("mock-credential"));
            write!(
                peer,
                "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        crate::proxy::https_ready();
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let answer = upload(client.post(url), "mock-credential", "ogg", b"OggSfixture");
        server.join().unwrap();
        answer
    }

    #[test]
    fn groq_upload_and_error_handling() {
        assert_eq!(
            fake(200, r#"{"text":"  Hello world  "}"#).unwrap(),
            "Hello world"
        );
        assert_eq!(fake(200, r#"{"text":" "}"#), Err(Failure::Silent));
        assert_eq!(fake(401, ""), Err(Failure::Key));
        assert_eq!(fake(429, ""), Err(Failure::Quota));
        assert_eq!(fake(500, ""), Err(Failure::Online));
    }

    #[test]
    fn groq_rejects_non_audio_and_large_files_before_key_access() {
        assert_eq!(format_of(b"OggSfixture"), Some("ogg"));
        assert_eq!(format_of(b"0000ftypM4A "), Some("m4a"));
        assert_eq!(format_of(b"not a clip"), None);
        assert!(!Key(Zeroizing::new("gsk_wrong\r\nheader".into())).valid());
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(LIMIT + 1).unwrap();
        assert_eq!(transcribe(file.path(), || true), Err(Failure::TooLarge));
    }

    #[test]
    fn groq_is_opt_in_and_restores_off() {
        let mut settings = crate::settings::Settings::default();
        assert!(!settings.groq_transcription);
        settings.speech_model = None;
        settings.groq_transcription = true;
        assert!(settings.active_speech_model().is_some());
        settings.groq_transcription = false;
        assert!(settings.active_speech_model().is_none());
        let dir = tempfile::tempdir().unwrap();
        let mut speech = crate::transcription::Speech::new(dir.path().into());
        let path = Path::new("fixture.ogg");
        let model = crate::transcription::SpeechModel::default();
        speech.fixture(path.into(), model, crate::transcription::State::Offer);
        "gsk_half_typed".clone_into(&mut speech.key.input);
        speech.set_online(true);
        assert!(speech.online);
        assert_eq!(speech.state(path, model), None);
        speech.set_online(false);
        assert!(!speech.online);
        assert_eq!(speech.key.input.as_str(), "gsk_half_typed");
    }

    #[test]
    fn a_key_is_checked_and_never_printed() {
        let key = |text: &str| Key(Zeroizing::new(text.to_owned()));
        assert!(key("gsk_0123456789abcdef").valid());
        for wrong in [
            "",
            "gsk_short",
            "sk-0123456789abcdef",
            "gsk_0123 456789abcdef",
        ] {
            assert!(!key(wrong).valid(), "{wrong}");
        }
        let action = crate::model::Action::SetGroqKey(Some(key("gsk_0123456789abcdef")));
        assert!(!format!("{action:?}").contains("0123"));

        let mut editor = Editor::default();
        editor.set(Some(key("hello")), &Waker::default());
        assert_eq!(editor.state, KeyState::Malformed);
        assert_eq!(editor.poll(), None);
    }

    /// Asks the real Groq about a key it cannot know.
    #[test]
    #[ignore = "goes online"]
    fn groq_refuses_a_made_up_key() {
        let made_up = Key(Zeroizing::new("gsk_thisisnotarealkey0123456789".into()));
        assert_eq!(accepted(&made_up, &format!("{API}/models")), Some(false));
        let request = client()
            .unwrap()
            .post(format!("{API}/audio/transcriptions"));
        assert_eq!(
            upload(request, &made_up, "ogg", b"OggSfixture"),
            Err(Failure::Key)
        );
    }
}
