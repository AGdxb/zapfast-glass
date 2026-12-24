use std::io::{BufRead, BufReader};
use std::net::TcpListener;

use super::helper::{pieces, to_engine_rate};
use super::*;

const MODEL: SpeechModel = SpeechModel::Parakeet;

fn tone(hertz: f32, rate: f32, count: usize) -> Vec<f32> {
    (0..count)
        .map(|index| (std::f32::consts::TAU * hertz * index as f32 / rate).sin() * 0.5)
        .collect()
}

fn loudest(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |most, sample| most.max(sample.abs()))
}

#[test]
fn speech_survives_the_engines_rate_and_what_would_fold_over_it_does_not() {
    let speech = to_engine_rate(&tone(1_000.0, 48_000.0, 48_000));
    assert_eq!(speech.len(), 16_000);
    let expected = tone(1_000.0, 16_000.0, 16_000);
    for (index, (heard, meant)) in speech
        .iter()
        .zip(&expected)
        .enumerate()
        .skip(50)
        .take(15_900)
    {
        assert!((heard - meant).abs() < 0.01, "{index}: {heard} for {meant}");
    }
    // 12 kHz would come out as a loud 4 kHz.
    let folded = to_engine_rate(&tone(12_000.0, 48_000.0, 48_000));
    assert!(loudest(&folded[50..15_950]) < 0.005);
    assert!(to_engine_rate(&[]).is_empty());
}

#[test]
fn long_speech_is_cut_in_its_pauses_and_nothing_is_lost() {
    let second = 16_000;
    let mut speech = tone(300.0, 16_000.0, 290 * second);
    for pause in [111, 215] {
        speech[pause * second..pause * second + second / 2].fill(0.0);
    }
    let cut = pieces(&speech);
    assert_eq!(cut.concat(), speech);
    assert_eq!(cut.len(), 3);
    for (piece, pause) in [(cut[0].len(), 111), (cut[0].len() + cut[1].len(), 215)] {
        assert!((pause * second..pause * second + second / 2).contains(&piece));
    }
    let short = tone(300.0, 16_000.0, 130 * second);
    assert_eq!(pieces(&short).len(), 1, "a short tail stays with the rest");
}

/// Waits for a request to end.
fn settled(speech: &Speech, audio: &Path) -> Option<State> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match speech.state(audio, MODEL) {
            Some(State::Waiting) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            state => return state,
        }
    }
}

#[test]
fn a_missing_model_is_offered_and_never_fetched_unasked() {
    let folder = tempfile::tempdir().unwrap();
    let mut speech = Speech::with(folder.path().join("speech"), None, None);
    let audio = Path::new("voice.ogg");
    assert_eq!(speech.state(audio, MODEL), None);
    speech.ask(audio.into(), MODEL, false, &Waker::default());
    assert_eq!(settled(&speech, audio), Some(State::Offer));
    assert_eq!(speech.state(audio, SpeechModel::Nemotron), None);
    assert!(!folder.path().join("speech").exists());
    assert!(!speech.downloaded(MODEL));
    speech.dismiss(audio);
    assert_eq!(speech.state(audio, MODEL), None);
}

/// A stand-in for the app's executable that runs `script`, with a model file
/// that has the right size and nothing in it.
#[cfg(unix)]
fn with_helper(folder: &Path, script: &str) -> Speech {
    use std::os::unix::fs::PermissionsExt;
    let program = folder.join("helper.sh");
    std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let file = std::fs::File::create(folder.join(MODEL.files()[0].name)).unwrap();
    file.set_len(MODEL.files()[0].bytes).unwrap();
    Speech::with(folder.to_owned(), None, Some(program))
}

#[test]
#[cfg(unix)]
fn the_helper_gets_the_audio_over_its_input_alone_and_its_answer_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let mut speech = with_helper(
        folder.path(),
        r#"request="$(cat)"
        [ "$*" = "--speech-helper" ] || exit 1
        case "$request" in *'"language":null'*'"audio":"secret-chat.ogg"'*) printf '{"text":"Hello there"}';; esac"#,
    );
    let audio = Path::new("secret-chat.ogg");
    speech.ask(audio.into(), MODEL, false, &Waker::default());
    assert_eq!(
        settled(&speech, audio),
        Some(State::Ready("Hello there".into()))
    );
    speech.dismiss(audio);
    assert!(speech.state(audio, MODEL).is_some(), "a text stays");
    let kept: Vec<_> = std::fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(kept.len(), 2, "nothing of it on the disk: {kept:?}");
}

#[test]
#[cfg(unix)]
fn a_helper_that_fails_or_crashes_says_so_and_can_be_tried_again() {
    let folder = tempfile::tempdir().unwrap();
    let audio = Path::new("voice.ogg");
    for (script, failure) in [
        (
            "cat >/dev/null; printf '{\"failed\":\"silent\"}'",
            Failure::Silent,
        ),
        ("kill -9 $$", Failure::Engine),
    ] {
        let mut speech = with_helper(folder.path(), script);
        for _ in 0..2 {
            speech.ask(audio.into(), MODEL, false, &Waker::default());
            assert_eq!(settled(&speech, audio), Some(State::Failed(failure)));
        }
    }
}

#[test]
#[cfg(unix)]
fn quitting_ends_a_helper_at_work() {
    let folder = tempfile::tempdir().unwrap();
    let mut speech = with_helper(folder.path(), "exec sleep 60");
    speech.ask("voice.ogg".into(), MODEL, false, &Waker::default());
    let deadline = Instant::now() + Duration::from_secs(10);
    while speech.shared.helper().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(speech.shared.helper().is_some());
    speech.shutdown();
    while speech.shared.helper().is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(speech.shared.helper().is_none());
}

#[test]
fn another_apps_copy_is_used_only_when_it_is_the_real_one() {
    let folder = tempfile::tempdir().unwrap();
    let snapshot = folder
        .path()
        .join("models--handy-computer--parakeet-unified-en-0.6b-gguf/snapshots/abc");
    std::fs::create_dir_all(&snapshot).unwrap();
    let larger = &MODEL.files()[1];
    let copy = snapshot.join(larger.name);
    let speech = Speech::with("nowhere".into(), Some(folder.path().into()), None);
    let mut trusted = HashMap::from([(copy.clone(), true)]);
    std::fs::write(&copy, b"cut short").unwrap();
    assert_eq!(locate(&speech.shared, MODEL, &mut trusted), None);
    std::fs::File::create(&copy)
        .unwrap()
        .set_len(larger.bytes)
        .unwrap();
    assert_eq!(
        locate(&speech.shared, MODEL, &mut trusted),
        Some(copy.clone())
    );
    trusted.insert(copy, false);
    assert_eq!(locate(&speech.shared, MODEL, &mut trusted), None);
}

/// Serves `content` for as many requests as `ranges` gets to hold, honouring
/// the range asked for.
fn serve(content: Vec<u8>, requests: usize) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/model", listener.local_addr().unwrap());
    let served = std::thread::spawn(move || {
        let mut ranges = Vec::new();
        for _ in 0..requests {
            let (mut stream, _) = listener.accept().unwrap();
            let mut range = String::new();
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let line = line.unwrap().to_ascii_lowercase();
                if let Some(value) = line.strip_prefix("range: bytes=") {
                    range = value.to_owned();
                }
                if line.is_empty() {
                    break;
                }
            }
            let (start, end) = range.split_once('-').unwrap();
            let body = &content[start.parse().unwrap()..=end.parse().unwrap()];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
            ranges.push(range);
        }
        ranges
    });
    (url, served)
}

#[test]
fn a_download_carries_on_where_it_broke_off_and_is_checked() {
    let content = b"a very small speech model".to_vec();
    let wanted = ModelFile {
        name: "small.gguf",
        bytes: content.len() as u64,
        // sha256 of the content above.
        sha256: "86a2b6962d7b1fa94d6bd30e8cac2e9180e7be344e3d793c9d85b97c96c70240",
    };
    let folder = tempfile::tempdir().unwrap();
    let speech = Speech::with(folder.path().to_owned(), None, None);
    let file = folder.path().join(wanted.name);
    let waker = Waker::default();

    std::fs::write(partial(&file), &content[..7]).unwrap();
    let (url, served) = serve(content.clone(), 1);
    let fetched = fetch(&speech.shared, MODEL, &wanted, &url, &waker);
    assert_eq!(fetched, Ok(Some(file.clone())));
    assert_eq!(served.join().unwrap(), ["7-24"]);
    assert_eq!(std::fs::read(&file).unwrap(), content);
    assert!(!partial(&file).exists());

    // What an earlier attempt left can be wrong too.
    std::fs::remove_file(&file).unwrap();
    std::fs::write(partial(&file), b"garbage").unwrap();
    let (url, served) = serve(content.clone(), 1);
    let fetched = fetch(&speech.shared, MODEL, &wanted, &url, &waker);
    assert_eq!(fetched, Err(Failure::Download));
    served.join().unwrap();
    assert!(!file.exists() && !partial(&file).exists());

    // Taken back: what has arrived stays for another time.
    std::fs::write(partial(&file), &content[..7]).unwrap();
    speech.shared.stop.store(true, Ordering::Relaxed);
    let fetched = fetch(
        &speech.shared,
        MODEL,
        &wanted,
        "http://127.0.0.1:1/",
        &waker,
    );
    assert_eq!(fetched, Ok(None));
    assert_eq!(std::fs::read(partial(&file)).unwrap(), &content[..7]);
}

#[test]
fn deleting_a_download_frees_its_space_and_leaves_nothing_behind() {
    let folder = tempfile::tempdir().unwrap();
    let mut speech = Speech::with(folder.path().to_owned(), None, None);
    let file = folder.path().join(MODEL.files()[0].name);
    std::fs::File::create(&file)
        .unwrap()
        .set_len(MODEL.files()[0].bytes)
        .unwrap();
    std::fs::write(partial(&file), b"part").unwrap();
    assert!(speech.downloaded(MODEL));
    speech.delete(MODEL).unwrap();
    assert!(!speech.downloaded(MODEL));
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    speech.delete(MODEL).unwrap();
}

/// The whole download, from where the app gets it.
#[test]
#[ignore = "downloads half a gigabyte from Hugging Face"]
fn the_model_downloads() {
    let folder = tempfile::tempdir().unwrap();
    let speech = Speech::with(folder.path().to_owned(), None, None);
    let file = download(&speech.shared, MODEL, &Waker::default());
    assert_eq!(file, Ok(Some(speech.shared.own_file(MODEL))));
    assert!(speech.downloaded(MODEL));
}

/// The engine itself, on a clip and a model named in the environment.
#[test]
#[ignore = "needs ZAPFAST_SPEECH_MODEL, ZAPFAST_SPEECH_AUDIO and ZAPFAST_SPEECH_EXPECT"]
fn the_engine_understands_a_clip() {
    let variable = |name: &str| std::env::var(name).unwrap();
    let text = helper::transcribe(&helper::Request {
        model: variable("ZAPFAST_SPEECH_MODEL").into(),
        language: std::env::var("ZAPFAST_SPEECH_LANGUAGE").ok(),
        audio: variable("ZAPFAST_SPEECH_AUDIO").into(),
    })
    .unwrap();
    println!("{text}");
    assert!(text.contains(&variable("ZAPFAST_SPEECH_EXPECT")), "{text}");
}
