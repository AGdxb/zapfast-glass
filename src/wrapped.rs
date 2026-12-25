//! Custom: a chat's year in numbers, as "Wrapped" shows it.
//!
//! Everything here works on what this computer already has and keeps nothing:
//! the messages are read once from the encrypted archive (see
//! `archive::wrapped`), counted, and dropped. What stays, in memory and only
//! while the view is open, is a [`Report`]: numbers, names' ids, and the
//! words, emoji and sites a chat uses most. No message is quoted anywhere.
//!
//! It began as a script by the user that read an exported chat. Reading the
//! archive instead knows people by their id rather than by whatever name an
//! export wrote, and sees what an export leaves out: reactions, who a reply
//! answers, what kind of attachment something is, how long a voice message.

mod text;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

/// Whoever a message is from: a canonical id, or [`ME`].
pub type Who = String;

/// This account, whatever its number.
pub const ME: &str = "me";

/// What a message is, as far as counting it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Photo,
    Video,
    Gif,
    Sticker,
    Voice {
        seconds: u32,
    },
    File,
    Poll,
    Deleted,
    Other,
    /// A call is no message: only its length counts.
    Call {
        seconds: u64,
    },
}

/// One message as the archive hands it over.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Unix seconds.
    pub at: i64,
    pub who: Who,
    pub kind: Kind,
    /// What its sender wrote, mentions taken out; empty for anything
    /// forwarded, which is somebody else's words.
    pub text: String,
    /// Whose message it answers.
    pub answers: Option<Who>,
    pub mentions: Vec<Who>,
    /// Who reacted, and with what.
    pub reactions: Vec<(Who, String)>,
}

/// A count that belongs to somebody.
pub type Share = (Who, u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Month {
    pub year: i16,
    pub month: i8,
    pub messages: u32,
    /// Who wrote the most in it.
    pub top: Share,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub start: DateTime,
    pub messages: u32,
    pub top: Share,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Silence {
    pub seconds: i64,
    pub from: DateTime,
    pub broken_by: Who,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Streak {
    pub days: u32,
    pub start: Date,
    pub end: Date,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Duo {
    pub a: Who,
    pub b: Who,
    /// How often one answered the other.
    pub exchanges: u32,
}

/// The longest stretch two people had the group to themselves.
#[derive(Clone, Debug, PartialEq)]
pub struct Rally {
    pub a: Who,
    pub b: Who,
    pub messages: u32,
    pub seconds: i64,
    pub start: DateTime,
}

/// A word somebody uses far more than the others do.
#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    pub word: String,
    pub count: u32,
    /// How many times as often as everybody else.
    pub times: f32,
}

/// One person's numbers.
#[derive(Clone, Debug, Default)]
pub struct Person {
    pub who: Who,
    pub messages: u32,
    pub words: u32,
    /// Messages with words in them, which the shares below are of.
    pub written: u32,
    pub photos: u32,
    pub videos: u32,
    pub gifs: u32,
    pub stickers: u32,
    pub voices: u32,
    pub voice_seconds: u64,
    pub links: u32,
    pub deleted: u32,
    pub one_word: u32,
    pub longest: u32,
    pub questions: u32,
    pub shouts: u32,
    pub laughs: u32,
    pub sorries: u32,
    pub emoji: u32,
    pub hours: [u32; 24],
    pub active_days: u32,
    pub streak: Streak,
    /// Turns taken, and the most messages in one of them.
    pub turns: u32,
    pub burst: u32,
    /// Conversations opened after three quiet hours, and ended before them.
    pub starts: u32,
    pub ends: u32,
    /// The usual time to answer, in seconds.
    pub reply: Option<f32>,
    pub mentions: u32,
    pub mentioned: u32,
    pub reacted: u32,
    pub reactions: u32,
    pub away: i64,
    pub top_emoji: Vec<(String, u32)>,
    pub signature: Vec<Signature>,
    pub persona: Persona,
}

impl Person {
    pub fn words_each(&self) -> f32 {
        ratio(self.words, self.written)
    }
    pub fn per_turn(&self) -> f32 {
        ratio(self.messages, self.turns)
    }
    /// The share sent between midnight and five.
    pub fn night(&self) -> f32 {
        ratio(self.hours[..5].iter().sum(), self.messages)
    }
    /// The share sent between six and noon.
    pub fn morning(&self) -> f32 {
        ratio(self.hours[6..12].iter().sum(), self.messages)
    }
    pub fn peak_hour(&self) -> usize {
        peak(&self.hours)
    }
}

/// Who somebody is in this chat: what they do more than the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Persona {
    #[default]
    Regular,
    MainCharacter,
    Novelist,
    MachineGun,
    NightOwl,
    EarlyBird,
    Speedrunner,
    Icebreaker,
    StickerDealer,
    Podcaster,
    Paparazzi,
    Interrogator,
    HypeMachine,
    CrowdPleaser,
    LaughTrack,
    CapsLock,
    LinkLord,
    EmojiPoet,
    Ghost,
}

/// One thing somebody is the best, or worst, at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Award {
    Talker,
    Novelist,
    Dry,
    MachineGun,
    Monologue,
    NightOwl,
    EarlyBird,
    Fastest,
    Slowest,
    Starter,
    Closer,
    Ghost,
    Streak,
    Laugher,
    Curious,
    Loud,
    Sorry,
    Stickers,
    Photos,
    Voice,
    Links,
    Reactor,
    Loved,
    Mentioned,
    Regrets,
}

/// Whom an award goes to: up to three, best first, with what earned it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranking {
    pub award: Award,
    pub places: Vec<(Who, f32)>,
}

/// A chat's numbers over one stretch of time.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// The year it covers, or `None` for all there is.
    pub year: Option<i16>,
    pub first: Date,
    pub last: Date,
    pub messages: u32,
    pub words: u32,
    pub active_days: u32,
    pub months: Vec<Month>,
    /// Messages on each day that had any.
    pub days: BTreeMap<Date, u32>,
    /// Messages in each week, by its Monday, quiet weeks included.
    pub weeks: Vec<(Date, u32)>,
    pub hours: [u32; 24],
    /// Monday first.
    pub weekdays: [u32; 7],
    pub busiest_day: Option<Moment>,
    pub busiest_hour: Option<Moment>,
    /// The most messages within five minutes.
    pub storm: Option<Moment>,
    pub silence: Option<Silence>,
    pub streak: Streak,
    /// Everybody who wrote, the most messages first.
    pub people: Vec<Person>,
    pub duos: Vec<Duo>,
    pub rally: Option<Rally>,
    pub top_words: Vec<(String, u32)>,
    pub top_emoji: Vec<(String, u32)>,
    pub top_reactions: Vec<(String, u32)>,
    pub sites: Vec<(String, u32)>,
    pub reactions: u32,
    pub photos: u32,
    pub videos: u32,
    pub gifs: u32,
    pub stickers: u32,
    pub voices: u32,
    pub voice_seconds: u64,
    pub links: u32,
    pub polls: u32,
    pub calls: u32,
    pub call_seconds: u64,
    pub awards: Vec<Ranking>,
}

impl Report {
    /// Days from the first message to the last, both counted.
    pub fn span(&self) -> u32 {
        days_between(self.first, self.last) as u32 + 1
    }

    pub fn peak_hour(&self) -> usize {
        peak(&self.hours)
    }

    /// The busiest day of the week, 0 for Monday.
    pub fn peak_weekday(&self) -> usize {
        peak(&self.weekdays)
    }

    pub fn person(&self, who: &str) -> Option<&Person> {
        self.people.iter().find(|person| person.who == who)
    }
}

/// What the view opens with.
#[derive(Clone, Debug)]
pub struct Wrapped {
    /// The latest year with something to tell.
    pub year: Report,
    /// All there is, when that is more than the year.
    pub all: Option<Report>,
    /// Whether the archive goes back to the year's beginning, or the chat's.
    pub complete: bool,
}

/// The year there is something to say about today: this one, or in January
/// the one that just ended.
pub fn latest_year() -> i16 {
    let today = TimeZone::system().to_datetime(jiff::Timestamp::now());
    today.year() - i16::from(today.month() == 1)
}

/// A chat's year on its way here from the phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearLoad {
    pub chat: String,
    pub year: i16,
    pub state: YearState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YearState {
    /// How far back it is, and how many messages came so far; `waiting` for
    /// the connection.
    Loading {
        reached: Option<i64>,
        added: usize,
        waiting: bool,
    },
    /// Nothing is left to ask for. `whole` if that is the entire year.
    Done { added: usize, whole: bool },
    /// The phone stopped answering.
    Silent { added: usize },
    /// The chat is gone or locked.
    Stopped,
}

/// Fewer messages than this tell no story.
pub const ENOUGH: usize = 50;

/// Counts a chat: its latest year, and everything. In January the year that
/// just ended is the one to look back on. `None` when there is too little.
/// The entries come oldest first.
pub fn wrap(entries: &[Entry], zone: &TimeZone, now: i64) -> Option<Wrapped> {
    let year_of = |at: i64| local(at, zone).date().year();
    let today = local(now, zone).date();
    let looking_back = today.year() - i16::from(today.month() == 1);
    let messages = entries.iter().filter(|entry| is_message(entry));
    let mut years: BTreeMap<i16, usize> = BTreeMap::new();
    for entry in messages {
        *years.entry(year_of(entry.at)).or_default() += 1;
    }
    let total: usize = years.values().sum();
    let year = *years
        .iter()
        .rev()
        .find(|(year, count)| **year <= looking_back && **count >= ENOUGH)
        .or_else(|| years.iter().rev().find(|(_, count)| **count >= ENOUGH))?
        .0;
    let within: Vec<&Entry> = entries
        .iter()
        .filter(|entry| year_of(entry.at) == year)
        .collect();
    let all =
        (total > years[&year]).then(|| report(&entries.iter().collect::<Vec<_>>(), zone, None));
    Some(Wrapped {
        year: report(&within, zone, Some(year)),
        all,
        complete: true,
    })
}

fn is_message(entry: &Entry) -> bool {
    !matches!(entry.kind, Kind::Call { .. })
}

fn local(at: i64, zone: &TimeZone) -> DateTime {
    let at = jiff::Timestamp::from_second(at).unwrap_or_default();
    zone.to_datetime(at)
}

fn ratio(part: u32, whole: u32) -> f32 {
    if whole == 0 {
        0.0
    } else {
        part as f32 / whole as f32
    }
}

fn peak<const N: usize>(counts: &[u32; N]) -> usize {
    // The first of equals.
    (0..N).rev().max_by_key(|index| counts[*index]).unwrap_or(0)
}

fn days_between(from: Date, to: Date) -> i32 {
    from.until(to).map_or(0, |span| span.get_days())
}

/// The highest counts first; equals in a fixed order.
fn top<K: Ord + Clone>(counts: &HashMap<K, u32>, most: usize) -> Vec<(K, u32)> {
    let mut all: Vec<(K, u32)> = counts.iter().map(|(key, n)| (key.clone(), *n)).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all.truncate(most);
    all
}

fn median(times: &mut [i64]) -> Option<f32> {
    if times.is_empty() {
        return None;
    }
    times.sort_unstable();
    let middle = times.len() / 2;
    Some(if times.len() % 2 == 1 {
        times[middle] as f32
    } else {
        (times[middle - 1] + times[middle]) as f32 / 2.0
    })
}

fn streak(days: &BTreeSet<Date>) -> Streak {
    let mut best = Streak::default();
    let mut run = Streak::default();
    for day in days {
        run = if run.days > 0 && days_between(run.end, *day) == 1 {
            Streak {
                days: run.days + 1,
                end: *day,
                ..run
            }
        } else {
            Streak {
                days: 1,
                start: *day,
                end: *day,
            }
        };
        if run.days > best.days {
            best = run;
        }
    }
    best
}

const HOUR: i64 = 3_600;
/// A pause this long ends a conversation.
const QUIET: i64 = 3 * HOUR;
/// An answer comes within this.
const ANSWER: i64 = 600;
/// Two people are talking to each other within this.
const EXCHANGE: i64 = 300;

/// What is counted of somebody while going through, beside their [`Person`].
#[derive(Default)]
struct Tally {
    days: BTreeSet<Date>,
    last: Option<i64>,
    answers: Vec<i64>,
    /// Messages with each word, and the days it was used on.
    words: HashMap<String, (u32, HashSet<Date>)>,
    emoji: HashMap<String, u32>,
}

fn report(entries: &[&Entry], zone: &TimeZone, year: Option<i16>) -> Report {
    let mut out = Report {
        year,
        ..Report::default()
    };
    let mut people: HashMap<Who, (Person, Tally)> = HashMap::new();
    let mut words: HashMap<String, u32> = HashMap::new();
    let mut emoji: HashMap<String, u32> = HashMap::new();
    let mut reactions: HashMap<String, u32> = HashMap::new();
    let mut sites: HashMap<String, u32> = HashMap::new();
    let mut months: BTreeMap<(i16, i8), HashMap<Who, u32>> = BTreeMap::new();
    let mut by_day: HashMap<Date, HashMap<Who, u32>> = HashMap::new();
    let mut by_hour: HashMap<(Date, i8), HashMap<Who, u32>> = HashMap::new();
    let mut duos: HashMap<(Who, Who), u32> = HashMap::new();

    for entry in entries {
        if let Kind::Call { seconds } = entry.kind
            && seconds > 0
        {
            out.calls += 1;
            out.call_seconds += seconds;
        }
    }
    let messages: Vec<&Entry> = entries
        .iter()
        .copied()
        .filter(|entry| is_message(entry))
        .collect();
    let Some((first, last)) = messages.first().zip(messages.last()) else {
        return out;
    };
    out.first = local(first.at, zone).date();
    out.last = local(last.at, zone).date();
    out.messages = messages.len() as u32;

    let mut previous: Option<&Entry> = None;
    let mut burst = 0;
    let mut window = 0;
    let mut storm = (0, 0, 0);
    for (index, entry) in messages.iter().enumerate() {
        let moment = local(entry.at, zone);
        let (date, hour) = (moment.date(), moment.hour());
        *months
            .entry((date.year(), date.month()))
            .or_default()
            .entry(entry.who.clone())
            .or_default() += 1;
        *by_day
            .entry(date)
            .or_default()
            .entry(entry.who.clone())
            .or_default() += 1;
        *by_hour
            .entry((date, hour))
            .or_default()
            .entry(entry.who.clone())
            .or_default() += 1;
        *out.days.entry(date).or_default() += 1;
        out.hours[hour as usize] += 1;
        out.weekdays[date.weekday().to_monday_zero_offset() as usize] += 1;

        while entry.at - messages[window].at > EXCHANGE {
            window += 1;
        }
        if index - window + 1 > storm.0 {
            storm = (index - window + 1, window, index);
        }

        for (who, reaction) in &entry.reactions {
            out.reactions += 1;
            *reactions.entry(text::plain_emoji(reaction)).or_default() += 1;
            if *who != entry.who {
                named(&mut people, who).0.reacted += 1;
                named(&mut people, &entry.who).0.reactions += 1;
            }
        }
        for who in &entry.mentions {
            if *who != entry.who {
                named(&mut people, who).0.mentioned += 1;
                named(&mut people, &entry.who).0.mentions += 1;
            }
        }

        // Turns, pauses and answers.
        let turn = previous.is_none_or(|previous| previous.who != entry.who);
        burst = if turn { 1 } else { burst + 1 };
        if let Some(before) = previous {
            let gap = entry.at - before.at;
            if out
                .silence
                .as_ref()
                .is_none_or(|silence| gap > silence.seconds)
            {
                out.silence = Some(Silence {
                    seconds: gap,
                    from: local(before.at, zone),
                    broken_by: entry.who.clone(),
                });
            }
            if gap >= QUIET {
                named(&mut people, &entry.who).0.starts += 1;
                named(&mut people, &before.who).0.ends += 1;
            }
            if turn && (1..=ANSWER).contains(&gap) {
                named(&mut people, &entry.who).1.answers.push(gap);
            }
            // A quote says whom it answers, however long ago; without one it
            // is whoever wrote last, if that was just now.
            let answered = entry
                .answers
                .as_ref()
                .or((turn && gap <= EXCHANGE).then_some(&before.who));
            if let Some(other) = answered.filter(|other| **other != entry.who) {
                let mut pair = [entry.who.clone(), other.clone()];
                pair.sort();
                let [a, b] = pair;
                *duos.entry((a, b)).or_default() += 1;
            }
        }

        let (person, tally) = named(&mut people, &entry.who);
        person.messages += 1;
        person.hours[hour as usize] += 1;
        person.turns += u32::from(turn);
        person.burst = person.burst.max(burst);
        tally.days.insert(date);
        if let Some(last) = tally.last {
            person.away = person.away.max(entry.at - last);
        }
        tally.last = Some(entry.at);
        match entry.kind {
            Kind::Photo => person.photos += 1,
            Kind::Video => person.videos += 1,
            Kind::Gif => person.gifs += 1,
            Kind::Sticker => person.stickers += 1,
            Kind::Voice { seconds } => {
                person.voices += 1;
                person.voice_seconds += u64::from(seconds);
            }
            Kind::Poll => out.polls += 1,
            Kind::Deleted => person.deleted += 1,
            Kind::Text | Kind::File | Kind::Other | Kind::Call { .. } => {}
        }

        let read = text::read(&entry.text);
        for site in &read.sites {
            *sites.entry(site.clone()).or_default() += 1;
        }
        person.links += read.links;
        for cluster in read.emoji {
            person.emoji += 1;
            *tally.emoji.entry(cluster.clone()).or_default() += 1;
            *emoji.entry(cluster).or_default() += 1;
        }
        person.laughs += u32::from(read.laughs);
        if read.words > 0 {
            person.written += 1;
            person.words += read.words;
            person.longest = person.longest.max(read.words);
            person.one_word += u32::from(read.words == 1);
            person.questions += u32::from(read.asks);
            person.shouts += u32::from(read.shouts);
            person.sorries += u32::from(read.sorry);
        }
        for word in read.telling {
            *words.entry(word.clone()).or_default() += 1;
            let used = tally.words.entry(word).or_default();
            used.0 += 1;
            used.1.insert(date);
        }
        previous = Some(entry);
    }

    let most = |counts: &HashMap<Who, u32>| top(counts, 1).into_iter().next().unwrap_or_default();
    out.active_days = out.days.len() as u32;
    out.streak = streak(&out.days.keys().copied().collect());
    out.months = months
        .iter()
        .map(|((year, month), counts)| Month {
            year: *year,
            month: *month,
            messages: counts.values().sum(),
            top: most(counts),
        })
        .collect();
    out.weeks = weeks(&out.days);
    out.busiest_day = by_day
        .iter()
        .max_by_key(|(date, counts)| (counts.values().sum::<u32>(), std::cmp::Reverse(**date)))
        .map(|(date, counts)| Moment {
            start: date.to_datetime(jiff::civil::Time::midnight()),
            messages: counts.values().sum(),
            top: most(counts),
        });
    out.busiest_hour = by_hour
        .iter()
        .max_by_key(|(hour, counts)| (counts.values().sum::<u32>(), std::cmp::Reverse(**hour)))
        .map(|((date, hour), counts)| Moment {
            start: date.at(*hour, 0, 0, 0),
            messages: counts.values().sum(),
            top: most(counts),
        });
    if storm.0 > 0 {
        let mut counts = HashMap::new();
        for entry in &messages[storm.1..=storm.2] {
            *counts.entry(entry.who.clone()).or_default() += 1;
        }
        out.storm = Some(Moment {
            start: local(messages[storm.1].at, zone),
            messages: storm.0 as u32,
            top: most(&counts),
        });
    }
    out.rally = rally(&messages, zone);
    out.duos = top(&duos, 24)
        .into_iter()
        .map(|((a, b), exchanges)| Duo { a, b, exchanges })
        .collect();
    out.top_words = top(&words, 24);
    out.top_emoji = top(&emoji, 12);
    out.top_reactions = top(&reactions, 8);
    out.sites = top(&sites, 6);

    let mut finished: Vec<Person> = Vec::new();
    for (who, (mut person, mut tally)) in people {
        // Only mentioned, or only ever reacted: they are not in the running.
        if person.messages == 0 {
            continue;
        }
        person.who = who;
        person.active_days = tally.days.len() as u32;
        person.streak = streak(&tally.days);
        person.reply = median(&mut tally.answers).filter(|_| tally.answers.len() >= 5);
        person.top_emoji = top(&tally.emoji, 3);
        person.signature = signature(&tally.words, person.written, &words, &messages);
        out.words += person.words;
        out.photos += person.photos;
        out.videos += person.videos;
        out.gifs += person.gifs;
        out.stickers += person.stickers;
        out.voices += person.voices;
        out.voice_seconds += person.voice_seconds;
        out.links += person.links;
        finished.push(person);
    }
    finished.sort_by(|a, b| b.messages.cmp(&a.messages).then_with(|| a.who.cmp(&b.who)));
    out.people = finished;
    cast(&mut out.people);
    out.awards = awards(&out.people);
    out
}

fn named<'a>(people: &'a mut HashMap<Who, (Person, Tally)>, who: &str) -> &'a mut (Person, Tally) {
    if !people.contains_key(who) {
        people.insert(who.to_owned(), Default::default());
    }
    people.get_mut(who).expect("just put there")
}

fn weeks(days: &BTreeMap<Date, u32>) -> Vec<(Date, u32)> {
    let monday = |date: Date| {
        let back = i64::from(date.weekday().to_monday_zero_offset());
        date.checked_sub(jiff::Span::new().days(back))
            .unwrap_or(date)
    };
    let mut weeks: BTreeMap<Date, u32> = BTreeMap::new();
    for (date, count) in days {
        *weeks.entry(monday(*date)).or_default() += count;
    }
    let (Some(first), Some(last)) = (weeks.keys().next().copied(), weeks.keys().last().copied())
    else {
        return Vec::new();
    };
    let mut all = Vec::new();
    let mut week = first;
    while week <= last {
        all.push((week, weeks.get(&week).copied().unwrap_or(0)));
        let Ok(next) = week.checked_add(jiff::Span::new().days(7)) else {
            break;
        };
        week = next;
    }
    all
}

/// Two people, nobody else, no pause over ten minutes, and both of them
/// really in it.
fn rally(messages: &[&Entry], zone: &TimeZone) -> Option<Rally> {
    let mut best: Option<(usize, usize, usize)> = None;
    let mut from = 0;
    while from < messages.len() {
        let mut pair = [&messages[from].who, &messages[from].who];
        let mut to = from + 1;
        while to < messages.len() && messages[to].at - messages[to - 1].at <= ANSWER {
            let who = &messages[to].who;
            if !pair.contains(&who) {
                if pair[0] != pair[1] {
                    break;
                }
                pair[1] = who;
            }
            to += 1;
        }
        let count = to - from;
        if pair[0] != pair[1] && count >= 12 && best.is_none_or(|(most, ..)| count > most) {
            let first = messages[from..to]
                .iter()
                .filter(|entry| entry.who == *pair[0])
                .count();
            if first * 5 >= count && (count - first) * 5 >= count {
                best = Some((count, from, to));
            }
        }
        // The one who spoke last may be in the next one too.
        let last = &messages[to - 1].who;
        let mut next = to - 1;
        while next > from && messages[next - 1].who == *last {
            next -= 1;
        }
        from = if next > from { next } else { to };
    }
    let (count, from, to) = best?;
    let a = messages[from].who.clone();
    let b = messages[from..to]
        .iter()
        .find(|entry| entry.who != a)?
        .who
        .clone();
    Some(Rally {
        a,
        b,
        messages: count as u32,
        seconds: messages[to - 1].at - messages[from].at,
        start: local(messages[from].at, zone),
    })
}

/// The words that give somebody away: used much more by them than by the
/// rest, and again and again. A word pasted twenty times in one afternoon is
/// not one, so it has to turn up on several days.
fn signature(
    used: &HashMap<String, (u32, HashSet<Date>)>,
    written: u32,
    everybody: &HashMap<String, u32>,
    messages: &[&Entry],
) -> Vec<Signature> {
    let others = (messages.len() as f32 - written as f32).max(1.0);
    let mut found: Vec<(f32, Signature)> = used
        .iter()
        .filter(|(word, (count, days))| *count >= 5 && days.len() >= 3 && word.chars().count() >= 3)
        .filter_map(|(word, (count, _))| {
            let rest = everybody
                .get(word)
                .copied()
                .unwrap_or(0)
                .saturating_sub(*count);
            let own = (*count as f32 + 0.5) / (written as f32 + 1.0);
            let theirs = (rest as f32 + 0.5) / (others + 1.0);
            let times = own / theirs;
            (times >= 1.8).then(|| {
                (
                    times.log2() * (*count as f32 + 1.0).log10(),
                    Signature {
                        word: word.clone(),
                        count: *count,
                        times,
                    },
                )
            })
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.word.cmp(&b.1.word)));
    found.into_iter().take(4).map(|(_, word)| word).collect()
}

/// What is held against the others' in a person.
type Measure<'a, T> = &'a dyn Fn(&Person) -> T;

/// Those who wrote enough for a share of it to mean something.
fn regulars(people: &[Person]) -> impl Iterator<Item = &Person> + Clone {
    let total: u32 = people.iter().map(|person| person.messages).sum();
    let enough = (total / 100).clamp(10, 300);
    people
        .iter()
        .filter(move |person| person.messages >= enough)
}

/// Gives everybody a part to play: the trait they stand out by the most, each
/// part once, whoever stands out furthest choosing first.
fn cast(people: &mut [Person]) {
    use Persona::*;
    let of = |part: u32, person: &Person| ratio(part, person.messages);
    let traits: [(Persona, Measure<'_, f32>, f32); 17] = [
        // What it is, how much of it there is, and the least that counts.
        (MainCharacter, &|p| p.messages as f32, 50.0),
        (Novelist, &|p| p.words_each(), 4.0),
        (MachineGun, &|p| p.per_turn(), 1.6),
        (NightOwl, &|p| p.night(), 0.05),
        (EarlyBird, &|p| p.morning(), 0.08),
        (
            Speedrunner,
            &|p| p.reply.map_or(0.0, |r| 60.0 / (r + 3.0)),
            1.0,
        ),
        (Icebreaker, &|p| p.starts as f32, 5.0),
        (StickerDealer, &|p| of(p.stickers, p), 0.03),
        (Podcaster, &|p| p.voice_seconds as f32 / 60.0, 3.0),
        (Paparazzi, &|p| of(p.photos + p.videos, p), 0.03),
        (Interrogator, &|p| ratio(p.questions, p.written), 0.08),
        (HypeMachine, &|p| of(p.reacted, p), 0.03),
        (CrowdPleaser, &|p| of(p.reactions, p), 0.03),
        (LaughTrack, &|p| of(p.laughs, p), 0.04),
        (CapsLock, &|p| ratio(p.shouts, p.written), 0.02),
        (LinkLord, &|p| of(p.links, p), 0.02),
        (EmojiPoet, &|p| of(p.emoji, p), 0.05),
    ];
    let mut claims: Vec<(f32, usize, Persona)> = Vec::new();
    let playing: Vec<usize> = {
        let regular: HashSet<&str> = regulars(people).map(|p| p.who.as_str()).collect();
        (0..people.len())
            .filter(|index| regular.contains(people[*index].who.as_str()))
            .collect()
    };
    for (persona, measure, least) in &traits {
        for index in &playing {
            let own = measure(&people[*index]);
            let rest: Vec<f32> = playing
                .iter()
                .filter(|other| *other != index)
                .map(|other| measure(&people[*other]))
                .collect();
            let usual = if rest.is_empty() {
                own / 2.0
            } else {
                rest.iter().sum::<f32>() / rest.len() as f32
            };
            let best = rest.iter().all(|other| *other <= own);
            if own >= *least && best {
                // At most eightfold: one sticker among none is no landslide.
                claims.push(((own / usual.max(own / 8.0)).ln(), *index, *persona));
            }
        }
    }
    claims.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| (a.1, a.2).cmp(&(b.1, b.2)))
    });
    let mut taken = HashSet::new();
    for (_, index, persona) in claims {
        if people[index].persona == Regular && taken.insert(persona) {
            people[index].persona = persona;
        }
    }
    // Nobody goes without: whoever leads in nothing that is left gets the
    // free part that suits them best.
    for index in &playing {
        if people[*index].persona != Regular {
            continue;
        }
        let average = |measure: &dyn Fn(&Person) -> f32| {
            let all: f32 = playing.iter().map(|other| measure(&people[*other])).sum();
            all / playing.len() as f32
        };
        let suits = traits
            .iter()
            .filter(|(persona, _, _)| !taken.contains(persona))
            .map(|(persona, measure, least)| {
                let own = measure(&people[*index]);
                (own / average(measure).max(*least), *persona)
            })
            .filter(|(suits, _)| *suits > 0.5)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, persona)) = suits {
            taken.insert(persona);
            people[*index].persona = persona;
        }
    }
    for (index, person) in people.iter_mut().enumerate() {
        if !playing.contains(&index) {
            person.persona = Ghost;
        }
    }
}

fn awards(people: &[Person]) -> Vec<Ranking> {
    use Award::*;
    let regulars = regulars(people);
    let share = |part: u32, person: &Person| 100.0 * ratio(part, person.written);
    let measures: [(Award, Measure<'_, Option<f32>>); 25] = [
        (Talker, &|p| Some(p.messages as f32)),
        (Novelist, &|p| Some(p.words_each())),
        (Dry, &|p| Some(share(p.one_word, p))),
        (MachineGun, &|p| Some(p.per_turn())),
        (Monologue, &|p| (p.burst > 2).then_some(p.burst as f32)),
        (NightOwl, &|p| Some(100.0 * p.night())),
        (EarlyBird, &|p| Some(100.0 * p.morning())),
        // Less is more in these two: the sign turns the order round.
        (Fastest, &|p| p.reply.map(|reply| -reply)),
        (Slowest, &|p| p.reply),
        (Starter, &|p| Some(p.starts as f32)),
        (Closer, &|p| Some(p.ends as f32)),
        (Ghost, &|p| (p.away >= 24 * HOUR).then_some(p.away as f32)),
        (Streak, &|p| {
            (p.streak.days > 2).then_some(p.streak.days as f32)
        }),
        (Laugher, &|p| Some(100.0 * ratio(p.laughs, p.messages))),
        (Curious, &|p| Some(share(p.questions, p))),
        (Loud, &|p| Some(p.shouts as f32)),
        (Sorry, &|p| Some(p.sorries as f32)),
        (Stickers, &|p| Some(p.stickers as f32)),
        (Photos, &|p| Some(p.photos as f32)),
        (Voice, &|p| Some(p.voice_seconds as f32)),
        (Links, &|p| Some(p.links as f32)),
        (Reactor, &|p| Some(p.reacted as f32)),
        (Loved, &|p| Some(p.reactions as f32)),
        (Mentioned, &|p| Some(p.mentioned as f32)),
        (Regrets, &|p| Some(p.deleted as f32)),
    ];
    measures
        .into_iter()
        .filter_map(|(award, measure)| {
            let mut places: Vec<(Who, f32)> = regulars
                .clone()
                .filter_map(|person| Some((person.who.clone(), measure(person)?)))
                .collect();
            places.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            places.truncate(3);
            for (_, value) in &mut places {
                *value = value.abs();
            }
            // Winning against nobody is no award, nor is winning with nothing
            // to show for it.
            places.retain(|(_, value)| *value > 0.0);
            let least = match award {
                Slowest => 45.0,
                NightOwl | EarlyBird | Curious | Dry => 3.0,
                Laugher => 2.0,
                Fastest | Novelist | MachineGun => 0.0,
                _ => 3.0,
            };
            (places.len() >= 2 && places[0].1 >= least).then_some(Ranking { award, places })
        })
        .collect()
}

#[cfg(test)]
mod tests;
