//! User-selected online transcription. Only the audio goes in the request.
//! Credentials live in a separate OS keyring entry and never in Settings.
use super::Failure;
use std::{io::Read, path::Path, time::Duration};
use zeroize::Zeroizing;

const ENDPOINT: &str = "https://api.groq.com/openai/v1/audio/transcriptions";
const LIMIT: u64 = 25_000_000;

fn credential() -> Result<keyring_core::Entry, Failure> {
    crate::archive::platform_store()
        .map_err(|_| Failure::Keyring)?
        .build("rocks.zapfast.ZapFast.Groq", "transcription", None)
        .map_err(|_| Failure::Keyring)
}

fn valid(key: &str) -> bool {
    key.starts_with("gsk_")
        && (16..=256).contains(&key.len())
        && key.bytes().all(|b| b.is_ascii_graphic())
}

#[derive(Default)]
pub(crate) struct Editor {
    pub input: Zeroizing<String>,
    pub status: Option<&'static str>,
    pending: Option<std::sync::mpsc::Receiver<&'static str>>,
}

impl Editor {
    pub fn busy(&mut self) -> bool {
        let Some(rx) = self.pending.as_ref() else {
            return false;
        };
        self.status = Some(match rx.try_recv() {
            Ok(text) => text,
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            Err(_) => "Key storage unavailable",
        });
        self.pending = None;
        false
    }

    pub fn update(&mut self, forget: bool, ctx: egui::Context) {
        if self.busy() {
            return;
        }
        let key = std::mem::take(&mut self.input);
        if !forget && !valid(key.trim()) {
            self.status = Some("Enter a valid Groq API key");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.status = Some("Updating key…");
        std::thread::spawn(move || {
            let result = match credential() {
                Ok(entry) if forget => match entry.delete_credential() {
                    Ok(()) | Err(keyring_core::Error::NoEntry) => "Key removed",
                    _ => "Couldn’t remove the key",
                },
                Ok(entry) => match entry.set_password(key.trim()) {
                    Ok(()) => "Key saved securely",
                    Err(_) => "Couldn’t save the key",
                },
                Err(_) => "Key storage unavailable",
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
}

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
    let ext = format_of(&bytes).ok_or(Failure::Format)?;
    let key = Zeroizing::new(credential()?.get_password().map_err(|e| match e {
        keyring_core::Error::NoEntry => Failure::Key,
        _ => Failure::Keyring,
    })?);
    if !valid(&key) {
        return Err(Failure::Key);
    }
    crate::proxy::https_ready();
    let mut builder = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(120));
    if let Some(proxy) = crate::proxy::reqwest_proxy() {
        builder = builder.proxy(proxy);
    }
    let client = builder.build().map_err(|_| Failure::Online)?;
    if !wanted() {
        return Err(Failure::Online);
    }
    upload(client.post(ENDPOINT), &key, ext, &bytes)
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
    ext: &str,
    audio: &[u8],
) -> Result<String, Failure> {
    let boundary = format!("ZapFast{:032x}", rand::random::<u128>());
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nwhisper-large-v3-turbo\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.{ext}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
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
        assert!(!valid("gsk_wrong\r\nheader"));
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
        speech.set_online(true);
        assert!(speech.online);
        assert_eq!(speech.state(path, model), None);
        speech.set_online(false);
        assert!(!speech.online);
    }
}
