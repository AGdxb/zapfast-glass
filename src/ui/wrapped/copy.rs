//! What the show says: every line of it, worked out from the numbers.

use jiff::civil::DateTime;

use super::scenes::day;
use super::stage::thousands;
use crate::wrapped::{Award, Person, Persona, Ranking, Report, Share, Signature, Who, YearState};

/// A bar of the months scene.
pub struct Column {
    pub label: String,
    pub name: String,
    pub messages: u32,
    pub top: Share,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The report’s months, or its weeks when there are hardly any months, or its
/// years when there are too many.
pub fn columns(report: &Report) -> Vec<Column> {
    let months = &report.months;
    if (3..=14).contains(&months.len()) {
        return months
            .iter()
            .map(|month| {
                let name = MONTHS[usize::from(month.month.unsigned_abs()) - 1];
                Column {
                    label: name[..3].to_owned(),
                    name: name.to_owned(),
                    messages: month.messages,
                    top: month.top.clone(),
                }
            })
            .collect();
    }
    if months.len() < 3 {
        let top = report
            .people
            .first()
            .map(|person| (person.who.clone(), person.messages))
            .unwrap_or_default();
        return report
            .weeks
            .iter()
            .map(|(monday, messages)| Column {
                label: day(*monday),
                name: format!("The week of {}", day(*monday)),
                messages: *messages,
                // Who led each week is not kept: the leader overall stands in.
                top: (top.0.clone(), top.1.min(*messages)),
            })
            .collect();
    }
    let mut years: Vec<Column> = Vec::new();
    for month in months {
        let label = month.year.to_string();
        match years.last_mut().filter(|year| year.label == label) {
            Some(year) => {
                year.messages += month.messages;
                if month.top.1 > year.top.1 {
                    year.top = month.top.clone();
                }
            }
            None => years.push(Column {
                name: label.clone(),
                label,
                messages: month.messages,
                top: month.top.clone(),
            }),
        }
    }
    years
}

pub fn range(report: &Report) -> String {
    let across = report.first.year() != report.last.year();
    let write = |date: jiff::civil::Date| {
        if across {
            date.strftime("%-d %b %Y").to_string()
        } else {
            day(date)
        }
    };
    let people = match report.people.len() {
        2 => "the two of you".to_owned(),
        count => format!("{count} people"),
    };
    format!(
        "{} – {}   ·   {people}",
        write(report.first),
        write(report.last)
    )
}

/// Books everybody has at least pretended to read, by their words.
const BOOKS: [(u32, &str); 9] = [
    (27_000, "Charlie and the Chocolate Factory"),
    (47_000, "The Great Gatsby"),
    (77_000, "the first Harry Potter"),
    (95_000, "The Hobbit"),
    (123_000, "Pride and Prejudice"),
    (190_000, "Harry Potter and the Goblet of Fire"),
    (257_000, "Harry Potter and the Order of the Phoenix"),
    (481_000, "The Lord of the Rings"),
    (587_000, "War and Peace"),
];

pub fn volume(report: &Report) -> String {
    let each = report.messages / report.active_days.max(1);
    let day = format!("That’s {} on every day you talked.", thousands(each));
    let words = thousands(report.words);
    match BOOKS.iter().rev().find(|(long, _)| *long <= report.words) {
        Some((long, book)) if report.words >= long * 2 => format!(
            "{day} {words} words in all: {book}, {} times over.",
            report.words / long
        ),
        Some((_, book)) => format!("{day} {words} words in all, more than {book}."),
        None => format!("{day} {words} words in all."),
    }
}

pub fn hour(hour: usize) -> String {
    if crate::util::twelve_hour_clock() {
        let half = if hour < 12 { "AM" } else { "PM" };
        // Never a line break between the two.
        format!("{}\u{a0}{half}", (hour + 11) % 12 + 1)
    } else {
        format!("{hour:02}:00")
    }
}

pub fn hour_emoji(hour: usize) -> &'static str {
    match hour {
        6..=10 => "☕",
        11..=16 => "☀️",
        17..=20 => "🌆",
        21..=23 => "🌙",
        _ => "🦉",
    }
}

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

pub fn clock(report: &Report) -> Vec<String> {
    let share = |hours: std::ops::Range<usize>| {
        100.0 * report.hours[hours].iter().sum::<u32>() as f32 / report.messages.max(1) as f32
    };
    let weekday = WEEKDAYS[report.peak_weekday()];
    let late = share(0..5);
    let mut facts = vec![format!(
        "{weekday}s are the loudest: {} messages.",
        thousands(report.weekdays[report.peak_weekday()])
    )];
    if late >= 1.0 {
        let verdict = match late {
            15.0.. => "Somebody call your parents.",
            7.0.. => "Go to bed.",
            _ => "Mostly well behaved.",
        };
        facts.push(format!(
            "{late:.0}% of it was sent between midnight and 5. {verdict}"
        ));
    }
    let quiet = (0..24)
        .min_by_key(|hour| report.hours[*hour])
        .unwrap_or_default();
    facts.push(format!(
        "The only peace and quiet is around {}.",
        hour(quiet)
    ));
    facts
}

pub fn streak(report: &Report) -> String {
    let run = report.streak;
    let span = report.span();
    let quiet = span - report.active_days.min(span);
    let dates = format!(
        "From {} to {}, not one day off.",
        day(run.start),
        day(run.end)
    );
    match quiet {
        0 => format!("{dates} And no quiet day at all."),
        1 => format!("{dates} In {span} days there was a single quiet one."),
        _ => format!(
            "{dates} You talked on {} of {span} days.",
            report.active_days
        ),
    }
}

pub struct Record {
    pub label: &'static str,
    pub value: String,
    pub detail: String,
}

fn when(at: DateTime) -> String {
    let clock = if crate::util::twelve_hour_clock() {
        "%-I:%M %p"
    } else {
        "%H:%M"
    };
    at.strftime(&format!("%a %-d %b, {clock}")).to_string()
}

pub fn span(seconds: i64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3_600 % 24, seconds / 60 % 60);
    let plural =
        |count: i64, unit: &str| format!("{count} {unit}{}", if count == 1 { "" } else { "s" });
    match (days, hours) {
        (0, 0) => plural(minutes.max(1), "minute"),
        (0, _) => plural(hours, "hour"),
        (_, 0) => plural(days, "day"),
        _ => format!("{}, {}", plural(days, "day"), plural(hours, "hour")),
    }
}

/// The largest unit alone: "4 days".
fn rounded(seconds: i64) -> String {
    let whole = span(seconds);
    whole.split(", ").next().unwrap_or_default().to_owned()
}

/// The awards to give when there is room for `most`: the ones that tell the
/// most first, but nobody clears the table while others go home with nothing.
pub fn given(report: &Report, most: usize) -> Vec<&Ranking> {
    use Award::*;
    const ORDER: [Award; 25] = [
        Talker, NightOwl, Closer, Stickers, Fastest, Novelist, Ghost, Loud, Dry, Starter, Voice,
        Loved, Laugher, Regrets, Photos, Streak, Slowest, Monologue, Curious, Links, Reactor,
        Sorry, Mentioned, EarlyBird, MachineGun,
    ];
    let mut waiting: Vec<&Ranking> = ORDER
        .iter()
        .filter_map(|award| report.awards.iter().find(|ranking| ranking.award == *award))
        .collect();
    let mut won: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut given = Vec::new();
    while given.len() < most && !waiting.is_empty() {
        let (index, _) = waiting
            .iter()
            .enumerate()
            .min_by_key(|(index, ranking)| {
                let already = won.get(ranking.places[0].0.as_str()).copied().unwrap_or(0);
                // Two more than the others is where it stops being fun.
                (already / 2, *index)
            })
            .expect("not empty");
        let ranking = waiting.remove(index);
        *won.entry(ranking.places[0].0.as_str()).or_default() += 1;
        given.push(ranking);
    }
    given
}

pub fn records(report: &Report, name: &dyn Fn(&str) -> String) -> Vec<Record> {
    let mut all = Vec::new();
    if let Some(day) = &report.busiest_day {
        all.push(Record {
            label: "The day nobody did anything else",
            value: format!("{} messages", thousands(day.messages)),
            detail: format!(
                "{}. {} sent {} of them.",
                day.start.strftime("%A, %-d %B"),
                name(&day.top.0),
                thousands(day.top.1)
            ),
        });
    }
    if let Some(storm) = report.storm.as_ref().filter(|storm| storm.messages >= 10) {
        let every = 300.0 / storm.messages as f32;
        all.push(Record {
            label: "Peak chaos",
            value: format!("{} in 5 minutes", thousands(storm.messages)),
            detail: format!("One every {every:.1} seconds, on {}.", when(storm.start)),
        });
    }
    if let Some(silence) = report
        .silence
        .as_ref()
        .filter(|silence| silence.seconds >= 7_200)
    {
        all.push(Record {
            label: "The great silence",
            value: span(silence.seconds),
            detail: format!(
                "From {}. {} cracked first.",
                when(silence.from),
                name(&silence.broken_by)
            ),
        });
    }
    if let Some(rally) = report.rally.as_ref().filter(|_| report.people.len() > 2) {
        all.push(Record {
            label: "Get your own chat",
            value: format!(
                "{} & {}, {} in a row",
                name(&rally.a),
                name(&rally.b),
                rally.messages
            ),
            detail: format!(
                "{}, just the two of them. {}.",
                span(rally.seconds),
                when(rally.start)
            ),
        });
    }
    all
}

pub fn ranking(report: &Report, name: &dyn Fn(&str) -> String) -> String {
    let first = &report.people[0];
    let share = 100.0 * first.messages as f32 / report.messages.max(1) as f32;
    let next = report
        .people
        .get(1)
        .map_or(0, |second| first.messages - second.messages);
    match report.people.as_slice() {
        [_, other] => format!(
            "{share:.0}% of everything. {} is {} messages behind.",
            name(&other.who),
            thousands(next)
        ),
        _ => format!(
            "{share:.0}% of everything, {} messages ahead of second place.",
            thousands(next)
        ),
    }
}

pub fn persona(persona: Persona) -> (&'static str, &'static str) {
    use Persona::*;
    match persona {
        Regular => (
            "The Glue",
            "Nothing works without them. Nobody has told them.",
        ),
        MainCharacter => (
            "The Main Character",
            "It’s their chat. Everyone else is a guest star.",
        ),
        Novelist => (
            "The Novelist",
            "Why say it in three words when there are forty?",
        ),
        MachineGun => ("The Machine Gun", "One thought. Nine messages."),
        NightOwl => (
            "The Night Owl",
            "Does their best work when everyone’s asleep.",
        ),
        EarlyBird => ("The Early Bird", "Good morning! Nobody asked."),
        Speedrunner => ("The Speedrunner", "Replies before you’ve finished typing."),
        Icebreaker => (
            "The Icebreaker",
            "Can’t stand a quiet chat for one more second.",
        ),
        StickerDealer => (
            "The Sticker Dealer",
            "Has one for this. Has one for everything.",
        ),
        Podcaster => (
            "The Podcaster",
            "A new episode just dropped. It’s eight minutes.",
        ),
        Paparazzi => ("The Paparazzi", "Photos, or it didn’t happen."),
        Interrogator => ("The Interrogator", "Where? When? Who’s going? Why?"),
        HypeMachine => ("The Hype Machine", "First to react. Every. Single. Time."),
        CrowdPleaser => ("The Crowd Pleaser", "Says anything, gets a reaction."),
        LaughTrack => ("The Laugh Track", "Laughs at everything. Yes, that too."),
        CapsLock => ("THE CAPS LOCK", "WHY ARE WE WHISPERING"),
        LinkLord => (
            "The Link Lord",
            "Has seen every reel. Sent you most of them.",
        ),
        EmojiPoet => ("The Emoji Poet", "Words are fine. Have you tried 😭?"),
        Ghost => ("The Ghost", "Reads everything. Says nothing. We see you."),
    }
}

/// An award’s emoji, title and explanation.
pub fn award(award: Award) -> (&'static str, &'static str, &'static str) {
    use Award::*;
    match award {
        Talker => (
            "📣",
            "Never Shuts Up",
            "The most messages, by sheer volume.",
        ),
        Novelist => ("📚", "Essay Writer", "The most words to a message."),
        Dry => (
            "🏜️",
            "Driest Texter",
            "The biggest share of one-word answers.",
        ),
        MachineGun => (
            "🔫",
            "Rapid Fire",
            "The most messages in a row before anyone gets a word in.",
        ),
        Monologue => (
            "🎤",
            "Talks to Themself",
            "The longest run of messages with nobody answering.",
        ),
        NightOwl => (
            "🦉",
            "Up Past Bedtime",
            "The biggest share sent between midnight and 5.",
        ),
        EarlyBird => (
            "🌅",
            "Morning Person",
            "The biggest share sent before noon.",
        ),
        Fastest => ("⚡", "Fastest Thumbs", "The quickest to answer, usually."),
        Slowest => (
            "🐌",
            "Will Reply Tomorrow",
            "The slowest to answer, usually.",
        ),
        Starter => (
            "🧊",
            "Icebreaker",
            "Woke the chat up after three quiet hours.",
        ),
        Closer => (
            "🚪",
            "Conversation Killer",
            "Said something, and then nobody did for three hours.",
        ),
        Ghost => (
            "👻",
            "Vanishing Act",
            "The longest anyone went without a word.",
        ),
        Streak => ("🔥", "Never Misses a Day", "The most days in a row."),
        Laugher => (
            "😂",
            "Easiest Crowd",
            "The biggest share of messages spent laughing.",
        ),
        Curious => (
            "🤔",
            "Just Asking",
            "The biggest share of messages that are questions.",
        ),
        Loud => ("📢", "NO INDOOR VOICE", "THE MOST MESSAGES IN ALL CAPS."),
        Sorry => ("🙏", "So, So Sorry", "Apologised the most."),
        Stickers => ("🃏", "Sticker Dealer", "Sent the most stickers."),
        Photos => ("📸", "Paparazzi", "Sent the most photos."),
        Voice => ("🎙️", "Podcast Host", "The most minutes of voice messages."),
        Links => ("🔗", "Link Lord", "Sent the most links."),
        Reactor => (
            "👀",
            "Reacts to Everything",
            "Handed out the most reactions.",
        ),
        Loved => ("❤️", "Fan Favourite", "Got the most reactions."),
        Mentioned => ("🎯", "Most Wanted", "Got tagged the most."),
        Regrets => ("🗑️", "Deleted the Evidence", "Took back the most messages."),
    }
}

/// What earned somebody an award.
pub fn earned(award: Award, value: f32) -> String {
    use Award::*;
    let count = || thousands(value.round() as u32);
    match award {
        Talker => format!("{} messages", count()),
        Novelist => format!("{value:.1} words a message"),
        Dry => format!("{value:.0}% one-worders"),
        MachineGun => format!("{value:.1} messages a turn"),
        Monologue => format!("{} in a row", count()),
        NightOwl => format!("{value:.0}% after midnight"),
        EarlyBird => format!("{value:.0}% before noon"),
        Fastest | Slowest if value < 90.0 => format!("{value:.0} seconds"),
        Fastest | Slowest => format!("{:.1} minutes", value / 60.0),
        Starter => format!("{} times", count()),
        Closer => format!("{} chats ended", count()),
        Ghost => format!("{} of silence", rounded(value as i64)),
        Streak => format!("{} days", count()),
        Laugher => format!("{value:.0}% laughing"),
        Curious => format!("{value:.0}% questions"),
        Loud => format!("{} SHOUTS", count()),
        Sorry => format!("{} sorries", count()),
        Stickers => format!("{} stickers", count()),
        Photos => format!("{} photos", count()),
        Voice => format!("{} of talking", rounded(value as i64)),
        Links => format!("{} links", count()),
        Reactor => format!("{} given", count()),
        Loved => format!("{} received", count()),
        Mentioned => format!("{} tags", count()),
        Regrets => format!("{} deleted", count()),
    }
}

pub fn duo(report: &Report, name: &dyn Fn(&str) -> String) -> String {
    let best = &report.duos[0];
    let mut line = format!(
        "They answered each other {} times. We’re all happy for them.",
        thousands(best.exchanges)
    );
    if let Some(last) = report.duos.last().filter(|_| report.duos.len() >= 3) {
        line.push_str(&format!(
            " {} & {}: {}. Say hi sometime.",
            name(&last.a),
            name(&last.b),
            thousands(last.exchanges)
        ));
    }
    line
}

pub fn times(signature: &Signature) -> String {
    if signature.times >= 40.0 {
        format!(
            "{} times. Basically nobody else.",
            thousands(signature.count)
        )
    } else {
        format!(
            "{:.0}× as often as the rest of you",
            signature.times.max(2.0)
        )
    }
}

pub fn reactions(report: &Report, name: &dyn Fn(&str) -> String) -> Option<String> {
    let (best, _) = report
        .top_reactions
        .first()
        .filter(|_| report.reactions >= 10)?;
    let loved = report.people.iter().max_by_key(|person| person.reactions)?;
    Some(format!(
        "Plus {} reactions, {best} above all. {} got the most: {}.",
        thousands(report.reactions),
        name(&loved.who),
        thousands(loved.reactions)
    ))
}

/// One tile of what was sent besides words. `value` writes the number as far
/// as it has counted up, 0 to 1.
pub struct Item {
    pub emoji: &'static str,
    pub label: &'static str,
    pub value: Box<dyn Fn(f32) -> String>,
    pub most: Option<Who>,
}

pub fn media(report: &Report) -> Vec<Item> {
    let mut all = Vec::new();
    let mut add = |emoji, label, count: u32, of: &dyn Fn(&Person) -> u64| {
        if count >= 3 {
            all.push((
                count,
                Item {
                    emoji,
                    label,
                    value: Box::new(move |x| thousands((count as f32 * x).round() as u32)),
                    most: report
                        .people
                        .iter()
                        .max_by_key(|person| of(person))
                        .map(|person| person.who.clone()),
                },
            ));
        }
    };
    add("🃏", "stickers", report.stickers, &|p| p.stickers.into());
    add("📸", "photos", report.photos, &|p| p.photos.into());
    add("🎬", "videos", report.videos, &|p| p.videos.into());
    add("🎞️", "GIFs", report.gifs, &|p| p.gifs.into());
    add("🔗", "links", report.links, &|p| p.links.into());
    let deleted = report.people.iter().map(|person| person.deleted).sum();
    add("🗑️", "deleted messages", deleted, &|p| {
        p.deleted.into()
    });
    all.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    let mut items: Vec<Item> = all.into_iter().map(|(_, item)| item).collect();
    // Time counts for more than numbers: these come first.
    let clock = |seconds: u64| {
        move |x: f32| {
            let minutes = (seconds as f32 / 60.0 * x).round() as u64;
            if minutes >= 60 {
                format!("{} h {} min", minutes / 60, minutes % 60)
            } else {
                format!("{minutes} min")
            }
        }
    };
    if report.voice_seconds >= 60 {
        items.insert(
            0,
            Item {
                emoji: "🎙️",
                label: "of voice messages",
                value: Box::new(clock(report.voice_seconds)),
                most: report
                    .people
                    .iter()
                    .max_by_key(|person| person.voice_seconds)
                    .map(|person| person.who.clone()),
            },
        );
    }
    if report.call_seconds >= 300 {
        items.insert(
            0,
            Item {
                emoji: "📞",
                label: "on calls",
                value: Box::new(clock(report.call_seconds)),
                most: None,
            },
        );
    }
    items
}

/// What a person’s file lists.
pub fn facts(person: &Person, report: &Report) -> Vec<(String, &'static str)> {
    let mut facts = vec![
        (thousands(person.messages), "messages"),
        (
            format!(
                "{:.0}%",
                100.0 * person.messages as f32 / report.messages.max(1) as f32
            ),
            "of the whole chat",
        ),
        (hour(person.peak_hour()), "favourite hour"),
    ];
    if let Some(reply) = person.reply {
        facts.push((earned(Award::Fastest, reply), "to answer, usually"));
    }
    facts.push((format!("{:.1}", person.words_each()), "words a message"));
    facts.push((person.burst.to_string(), "messages in one breath"));
    facts.push((person.streak.days.to_string(), "days in a row"));
    facts
}

pub struct Duel {
    pub label: &'static str,
    pub values: [String; 2],
    pub winner: Option<usize>,
}

pub fn duels(a: &Person, b: &Person) -> Vec<Duel> {
    let duel = |label, of: &dyn Fn(&Person) -> f32, write: &dyn Fn(f32) -> String, less: bool| {
        let values = [of(a), of(b)];
        let written = values.map(write);
        // What reads the same is a draw.
        let winner =
            (written[0] != written[1]).then(|| usize::from((values[0] < values[1]) != less));
        Duel {
            label,
            values: written,
            winner,
        }
    };
    let count = |value: f32| thousands(value as u32);
    vec![
        duel("messages", &|p| p.messages as f32, &count, false),
        duel(
            "words a message",
            &|p| p.words_each(),
            &|v| format!("{v:.1}"),
            false,
        ),
        duel(
            "time to answer",
            &|p| p.reply.unwrap_or(f32::MAX),
            &|v| {
                if v == f32::MAX {
                    "never".into()
                } else {
                    earned(Award::Fastest, v)
                }
            },
            true,
        ),
        duel("chats started", &|p| p.starts as f32, &count, false),
        duel(
            "late-night share",
            &|p| 100.0 * p.night(),
            &|v| format!("{v:.0}%"),
            false,
        ),
        duel("stickers", &|p| p.stickers as f32, &count, false),
        duel("reactions got", &|p| p.reactions as f32, &count, false),
    ]
}

/// How the fetching of a year is going, and what whoever waits should know.
pub fn loading(year: i16, state: YearState) -> [String; 2] {
    let YearState::Loading {
        reached,
        added,
        waiting,
    } = state
    else {
        return Default::default();
    };
    if waiting {
        return [
            format!("Waiting for the connection to load {year}"),
            "It goes on by itself.".to_owned(),
        ];
    }
    let day = reached
        .and_then(|at| jiff::Timestamp::from_second(at).ok())
        .map(|at| jiff::tz::TimeZone::system().to_datetime(at))
        .map(|at| at.strftime("%-d %B").to_string());
    let so_far = match (day, added) {
        (Some(day), 0) => format!("Asking your phone for everything before {day}"),
        (Some(day), _) => format!(
            "Loading {year}: back to {day}, {} more messages",
            thousands(added.try_into().unwrap_or(u32::MAX))
        ),
        (None, _) => format!("Asking your phone for {year}"),
    };
    [
        so_far,
        "Keep WhatsApp open on your phone. You can leave this, it carries on.".to_owned(),
    ]
}
