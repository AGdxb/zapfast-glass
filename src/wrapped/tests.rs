use super::text::{plain_emoji, read};
use super::*;

/// 2026-03-02, a Monday, 00:00 UTC.
const MONDAY: i64 = 1_772_409_600;

fn say(at: i64, who: &str, text: &str) -> Entry {
    Entry {
        at: MONDAY + at,
        who: who.into(),
        kind: Kind::Text,
        text: text.into(),
        answers: None,
        mentions: Vec::new(),
        reactions: Vec::new(),
    }
}

fn whole(entries: &[Entry]) -> Report {
    report(&entries.iter().collect::<Vec<_>>(), &TimeZone::UTC, None)
}

#[test]
fn a_message_is_read_for_words_links_emoji_and_tone() {
    let read = read("Bro BRO look: https://www.instagram.com/reel/x?igsh=1 it's fire 😭😭👍🏽 haha?");
    assert_eq!(read.words, 6);
    assert_eq!(read.telling, ["bro", "fire"]);
    assert_eq!((read.links, read.sites), (1, vec!["instagram.com".into()]));
    assert_eq!(read.emoji, ["😭", "😭", "👍"]);
    assert!(read.laughs && read.asks && !read.shouts && !read.sorry);
    assert!(super::text::read("NO WAY!!").shouts);
    assert!(!super::text::read("OK").shouts, "too short to be a shout");
    assert!(super::text::read("my bad, sorry").sorry);
    for laugh in ["hahaha", "hehe", "lmaooo", "LOL", "lolol", "xD"] {
        assert!(super::text::read(laugh).laughs, "{laugh}");
    }
    for word in ["lola", "head", "ah", "rofler", "hat"] {
        assert!(!super::text::read(word).laughs, "{word}");
    }
    assert_eq!(super::text::read("नमस्ते दोस्त").telling, ["नमस्ते", "दोस्त"]);
    assert_eq!(plain_emoji("👩🏿‍🚀"), "👩‍🚀");
}

#[test]
fn pasted_code_is_nobodys_catchphrase() {
    let code = "<div class=\"card\"><span>{title}</span></div>";
    assert!(read(code).telling.is_empty());
    let mut chat = Vec::new();
    for hour in 0..40 {
        chat.push(say(hour * 60, "a", "gradient gradient"));
        chat.push(say(hour * 60 + 30, "b", "whatever"));
    }
    for day in 0..6 {
        chat.push(say((day + 1) * 86_400, "b", "yallah everyone"));
    }
    let report = whole(&chat);
    let words = |who: &str| -> Vec<String> {
        report
            .person(who)
            .unwrap()
            .signature
            .iter()
            .map(|s| s.word.clone())
            .collect()
    };
    assert!(words("a").is_empty(), "all of it in one evening");
    assert_eq!(words("b"), ["everyone", "yallah"]);
}

#[test]
fn time_is_counted_where_the_reader_is() {
    let dubai = TimeZone::fixed(jiff::tz::offset(4));
    let chat = [say(21 * 3_600, "a", "late"), say(22 * 3_600, "b", "later")];
    let entries: Vec<&Entry> = chat.iter().collect();
    let there = report(&entries, &dubai, None);
    assert_eq!(there.hours[1], 1, "nine in the evening UTC is one at night");
    assert_eq!(there.weekdays, [0, 2, 0, 0, 0, 0, 0]);
    assert_eq!(whole(&chat).weekdays, [2, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn turns_pauses_answers_and_storms() {
    let mut chat = vec![
        say(0, "a", "one"),
        say(10, "a", "two"),
        say(14, "b", "three"),
        say(20, "a", "four"),
    ];
    chat.push(say(20 + 5 * 3_600, "c", "anyone?"));
    for second in 0..30 {
        let who = if second % 3 == 0 { "b" } else { "c" };
        chat.push(say(100_000 + second * 5, who, "go"));
    }
    let report = whole(&chat);
    let [a, b, c] = ["a", "b", "c"].map(|who| report.person(who).unwrap());
    assert_eq!((a.messages, a.turns, a.burst), (3, 2, 2));
    assert_eq!((c.starts, a.ends), (1, 1));
    assert_eq!((b.starts, c.ends), (1, 1));
    assert_eq!(report.storm.as_ref().unwrap().messages, 30);
    assert_eq!(report.storm.as_ref().unwrap().top.0, "c");
    let silence = report.silence.as_ref().unwrap();
    assert_eq!((silence.seconds, silence.broken_by.as_str()), (81_980, "b"));
    let duo = &report.duos[0];
    assert_eq!(
        (duo.a.as_str(), duo.b.as_str(), duo.exchanges),
        ("b", "c", 19)
    );
    let rally = report.rally.as_ref().unwrap();
    assert_eq!((rally.messages, rally.seconds), (30, 145));
}

#[test]
fn a_reply_counts_for_whom_it_quotes_and_a_reaction_for_whom_it_reaches() {
    let mut late = say(900, "c", "agreed");
    late.answers = Some("a".into());
    late.mentions = vec!["b".into()];
    let mut loved = say(1_000, "a", "look at this");
    loved.reactions = vec![("b".into(), "❤️".into()), ("a".into(), "👍🏿".into())];
    let report = whole(&[say(0, "a", "hello"), say(5, "b", "hey"), late, loved]);
    let pairs: Vec<_> = report
        .duos
        .iter()
        .map(|duo| (duo.a.as_str(), duo.b.as_str(), duo.exchanges))
        .collect();
    assert_eq!(pairs, [("a", "c", 2), ("a", "b", 1)]);
    assert_eq!(report.reactions, 2);
    assert_eq!(report.top_reactions[1].0, "👍");
    let [a, b, c] = ["a", "b", "c"].map(|who| report.person(who).unwrap());
    assert_eq!((a.reactions, a.reacted), (1, 0), "not one's own");
    assert_eq!((b.reacted, b.mentioned, c.mentions), (1, 1, 1));
}

#[test]
fn streaks_weeks_and_absences() {
    let mut chat: Vec<Entry> = [0, 1, 2, 3, 20, 21]
        .iter()
        .map(|day| say(day * 86_400 + 60, "a", "x"))
        .collect();
    chat.push(say(21 * 86_400 + 120, "b", "x"));
    let report = whole(&chat);
    assert_eq!(
        (report.streak.days, report.active_days, report.span()),
        (4, 6, 22)
    );
    let weeks: Vec<u32> = report.weeks.iter().map(|(_, count)| *count).collect();
    assert_eq!(weeks, [4, 0, 1, 2], "a quiet week is there too");
    assert_eq!(report.person("a").unwrap().away, 17 * 86_400);
}

#[test]
fn everybody_gets_a_different_part() {
    let mut chat = Vec::new();
    for turn in 0..60 {
        let at = turn * 4_000;
        chat.push(say(
            at,
            "poet",
            "this is a rather long message with a great many words in it",
        ));
        for burst in 0..5 {
            chat.push(say(at + 10 + burst, "gun", "bang"));
        }
        chat.push(say(at + 30, "asker", "why?"));
        let mut sticker = say(at + 40, "sticky", "");
        sticker.kind = Kind::Sticker;
        chat.push(sticker);
    }
    chat.push(say(300_000, "lurker", "hi"));
    let report = whole(&chat);
    let part = |who: &str| report.person(who).unwrap().persona;
    assert_eq!(part("poet"), Persona::Novelist);
    assert_eq!(part("sticky"), Persona::StickerDealer);
    assert_eq!(part("asker"), Persona::Interrogator);
    assert!(matches!(
        part("gun"),
        Persona::MachineGun | Persona::MainCharacter
    ));
    assert_eq!(part("lurker"), Persona::Ghost);
    for ranking in &report.awards {
        assert!((2..=3).contains(&ranking.places.len()), "{ranking:?}");
        assert!(ranking.places.iter().all(|(who, _)| who != "lurker"));
    }
    let fastest = report
        .awards
        .iter()
        .find(|r| r.award == Award::Fastest)
        .unwrap();
    assert!(fastest.places[0].1 <= fastest.places[1].1);
}

#[test]
fn the_year_that_tells_something_is_the_one_shown() {
    let year = 365 * 86_400;
    let chat = |start: i64, count: i64| -> Vec<Entry> {
        (0..count)
            .map(|n| say(start + n * 3_600, "a", "x"))
            .collect()
    };
    let now = |at: i64| MONDAY + at;
    let mut both = chat(-year, 80);
    both.extend(chat(0, 90));
    let wrapped = wrap(&both, &TimeZone::UTC, now(100 * 86_400)).unwrap();
    assert_eq!((wrapped.year.year, wrapped.year.messages), (Some(2026), 90));
    assert_eq!(wrapped.all.unwrap().messages, 170);
    let selected = wrap_year(&both, &TimeZone::UTC, now(100 * 86_400), Some(2025)).unwrap();
    assert_eq!(
        (selected.year.year, selected.year.messages),
        (Some(2025), 80)
    );
    assert!(wrap_year(&both, &TimeZone::UTC, now(100 * 86_400), Some(2024)).is_none());
    // The following January looks back, not at a few days of the new year.
    both.extend(chat(306 * 86_400, 60));
    let january = wrap(&both, &TimeZone::UTC, now(310 * 86_400)).unwrap();
    assert_eq!(january.year.year, Some(2026));
    // One year is all there is.
    let one = wrap(&chat(0, 90), &TimeZone::UTC, now(100 * 86_400)).unwrap();
    assert!(one.all.is_none());
    assert!(wrap(&chat(0, 20), &TimeZone::UTC, now(0)).is_none());
}

#[test]
fn a_call_is_no_message() {
    let mut chat: Vec<Entry> = (0..60).map(|n| say(n * 60, "a", "x")).collect();
    let mut call = say(4_000, "b", "");
    call.kind = Kind::Call { seconds: 1_800 };
    chat.push(call);
    let report = whole(&chat);
    assert_eq!((report.messages, report.people.len()), (60, 1));
    assert_eq!((report.calls, report.call_seconds), (1, 1_800));
}

/// Counts an exported chat and prints the numbers alone, to hold them against
/// another tool's. `ZAPFAST_WRAPPED_NAMES` joins the names one person has in
/// the export: `old=new,other=new`.
#[test]
#[ignore = "needs ZAPFAST_WRAPPED_EXPORT"]
fn an_export_counts_up() {
    let path = std::env::var("ZAPFAST_WRAPPED_EXPORT").unwrap();
    let names: HashMap<String, String> = std::env::var("ZAPFAST_WRAPPED_NAMES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .map(|(old, new)| (old.to_owned(), new.to_owned()))
        .collect();
    let mut entries: Vec<Entry> = Vec::new();
    for line in std::fs::read_to_string(path).unwrap().lines().skip(4) {
        let parsed = line.split_once(" - ").and_then(|(stamp, rest)| {
            let at = DateTime::strptime("%d/%m/%Y, %H:%M:%S", stamp).ok()?;
            let (who, text) = rest.split_once(": ")?;
            Some((TimeZone::UTC.to_timestamp(at).ok()?.as_second(), who, text))
        });
        if let Some((at, who, text)) = parsed {
            let who = names.get(who).cloned().unwrap_or_else(|| who.to_owned());
            entries.push(Entry {
                at,
                who,
                ..say(0, "", text)
            });
        }
    }
    let zone = TimeZone::get("Asia/Dubai").unwrap();
    let started = std::time::Instant::now();
    let report = wrap(&entries, &zone, entries.last().unwrap().at)
        .unwrap()
        .year;
    println!("{} entries in {:?}", entries.len(), started.elapsed());
    println!(
        "messages {} active {} span {}",
        report.messages,
        report.active_days,
        report.span()
    );
    println!("streak {:?}", report.streak);
    println!(
        "peak hour {} weekday {}",
        report.peak_hour(),
        report.peak_weekday()
    );
    println!(
        "day {:?}",
        report
            .busiest_day
            .as_ref()
            .map(|m| (m.start.date(), m.messages))
    );
    println!(
        "hour {:?}",
        report.busiest_hour.as_ref().map(|m| (m.start, m.messages))
    );
    println!(
        "storm {:?}",
        report.storm.as_ref().map(|m| (m.start, m.messages))
    );
    println!(
        "silence {:?}",
        report
            .silence
            .as_ref()
            .map(|s| (s.seconds as f32 / 3600.0, s.from))
    );
    println!(
        "rally {:?}",
        report
            .rally
            .as_ref()
            .map(|r| (r.messages, r.seconds / 60, r.start))
    );
    for (index, p) in report.people.iter().enumerate() {
        println!(
            "person {index}: {} msgs burst {} per turn {:.2} starts {} ends {} reply {:?} streak {} away {:.1}h night {:.1}% part {:?}",
            p.messages,
            p.burst,
            p.per_turn(),
            p.starts,
            p.ends,
            p.reply,
            p.streak.days,
            p.away as f32 / 3600.0,
            100.0 * p.night(),
            p.persona
        );
    }
}
