//! Time spent per map, read from the game's own log file, and gains between readings of the screen.
use crate::{
    maps::Map,
    overlay::ticks,
    stash::{Stack, unix_time},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    time::{Duration, Instant},
};

/// How far back to look for the area the player is already in, and for the levels of characters.
const LOOKBACK: u64 = 16 * 1024 * 1024;

/// All XP a character has at each level, from the game's own files as published for patch 1.0.1 on
/// https://exiledb.com/tools/experience. https://poe2db.tw/us/Experience has the same numbers.
#[rustfmt::skip]
const XP: [u32; 100] = [0, 525, 1_760, 3_781, 7_184, 12_186, 19_324, 29_377, 43_181, 61_693, 85_990, 117_506, 157_384, 207_736, 269_997, 346_462, 439_268, 551_295, 685_171, 843_709, 1_030_734, 1_249_629, 1_504_995, 1_800_847, 2_142_652, 2_535_122, 2_984_677, 3_496_798, 4_080_655, 4_742_836, 5_490_247, 6_334_393, 7_283_446, 8_348_398, 9_541_110, 10_874_351, 12_361_842, 14_018_289, 15_859_432, 17_905_634, 20_171_471, 22_679_999, 25_456_123, 28_517_857, 31_897_771, 35_621_447, 39_721_017, 44_225_461, 49_176_560, 54_607_467, 60_565_335, 67_094_245, 74_247_659, 82_075_627, 90_631_041, 99_984_974, 110_197_515, 121_340_161, 133_497_202, 146_749_362, 161_191_120, 176_922_628, 194_049_893, 212_684_946, 232_956_711, 255_001_620, 278_952_403, 304_972_236, 333_233_648, 363_906_163, 397_194_041, 433_312_945, 472_476_370, 514_937_180, 560_961_898, 610_815_862, 664_824_416, 723_298_169, 786_612_664, 855_129_128, 929_261_318, 1_009_443_795, 1_096_169_525, 1_189_918_242, 1_291_270_350, 1_400_795_257, 1_519_130_326, 1_646_943_474, 1_784_977_296, 1_934_009_687, 2_094_900_291, 2_268_549_086, 2_455_921_256, 2_658_074_992, 2_876_116_901, 3_111_280_300, 3_364_828_162, 3_638_186_694, 3_932_818_530, 4_250_334_444];

/// All XP of a character at a level, where 90.5 is half of the XP bar at level 90.
fn total_xp(level: f64) -> f64 {
    let level = level.clamp(1.0, 100.0);
    let index = level as usize - 1;
    let start = f64::from(XP[index]);
    let next = XP.get(index + 1).map_or(start, |next| f64::from(*next));
    start + (next - start) * level.fract()
}

/// An area as the game's log tells it. Unlike runs, these outlast `Session::reset`.
struct Visit {
    area: String,
    seed: String,
    name: String,
    level: u32,
    /// Local time in seconds since 1970.
    entered: u64,
    left: u64,
    time: Duration,
    /// By character, party members included.
    deaths: HashMap<String, u32>,
}

pub struct Run {
    area: String,
    seed: String,
    pub name: String,
    pub level: u32,
    time: Duration,
    /// In levels.
    pub xp: Option<Share>,
    /// The same in XP points, if the character's level is known.
    pub points: Option<Share>,
    pub gold: Option<Share>,
}

/// What a map gave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub amount: f64,
    /// Several maps were run between two readings, so this is a guess by time spent.
    pub guess: bool,
}

/// Less time than this in a map between two readings is walking out, not playing.
const MOMENT: Duration = Duration::from_secs(10);

/// Divides a gain between the maps played since the last reading, whose times `before` holds.
fn divide(
    runs: &mut [Run],
    times: &[Duration],
    before: &[Duration],
    gain: f64,
    of: fn(&mut Run) -> &mut Option<Share>,
) {
    let spent = |i: usize| times[i].saturating_sub(before.get(i).copied().unwrap_or_default());
    let most = (0..times.len()).map(spent).max().unwrap_or_default();
    // In town or hideout only: nothing to do with a map.
    if most.is_zero() {
        return;
    }
    let played: Vec<_> = (0..times.len())
        .filter(|&i| !spent(i).is_zero() && (spent(i) >= MOMENT || most < MOMENT))
        .collect();
    let total: Duration = played.iter().map(|&i| spent(i)).sum();
    for &i in &played {
        let share = of(&mut runs[i]).get_or_insert_default();
        share.amount += gain * spent(i).as_secs_f64() / total.as_secs_f64();
        share.guess |= played.len() > 1;
    }
}

/// The least time between two readings that gives a usable hourly rate.
pub const MIN_GAP: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
pub struct Gain {
    first: (Instant, f64),
    last: (Instant, f64),
}

impl Gain {
    fn record(gain: &mut Option<Self>, at: Instant, value: f64) {
        let first = gain.map_or((at, value), |g| g.first);
        *gain = Some(Self { first, last: (at, value) });
    }

    pub fn total(&self) -> f64 {
        self.last.1 - self.first.1
    }

    pub fn per_hour(&self) -> Option<f64> {
        let time = self.last.0 - self.first.0;
        (time >= MIN_GAP).then(|| self.total() / time.as_secs_f64() * 3600.0)
    }
}

/// What the stash gained, counted in items so that price changes are not taken for profit.
#[derive(Clone, Default)]
struct Profit {
    /// Each tab's last contents, and how many maps had been run by then.
    tabs: HashMap<String, (Vec<Stack>, usize)>,
    /// In divine orbs. `None` until some tab was read twice.
    total: Option<f64>,
    by_run: HashMap<usize, f64>,
}

impl Profit {
    fn record(&mut self, tab: &str, stacks: &[Stack], runs: usize) {
        let Some((before, since)) = self.tabs.insert(tab.to_owned(), (stacks.to_vec(), runs))
        else {
            return;
        };
        let worth = |stack: &Stack| stack.price.map_or(0.0, |price| price.divine);
        let now: f64 = stacks.iter().map(|s| worth(s) * f64::from(s.count)).sum();
        let then = before.iter().map(|old| {
            let price = stacks.iter().find(|s| s.name == old.name).unwrap_or(old);
            worth(price) * f64::from(old.count)
        });
        let gain = now - then.sum::<f64>();
        *self.total.get_or_insert_default() += gain;
        // Nobody can tell which of these maps an item came from.
        for run in since..runs {
            *self.by_run.entry(run).or_default() += gain / (runs - since) as f64;
        }
    }
}

/// One past session, as kept in the history file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// Unix time. Also tells sessions apart.
    pub started: u64,
    pub seconds: u64,
    pub maps: usize,
    pub map_seconds: u64,
    /// In levels.
    pub xp_per_hour: Option<f64>,
    pub gold_per_hour: Option<f64>,
    /// In divine orbs.
    pub profit: Option<f64>,
}

/// Adds the summary, or updates the one of the same session.
pub fn remember(history: &mut Vec<Summary>, summary: Summary) {
    history.retain(|old| old.started != summary.started);
    if summary.maps > 0 {
        history.push(summary);
    }
}

/// How many days `by_day` covers, today included.
pub const DAYS: usize = 14;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Day {
    pub maps: usize,
    pub map_seconds: u64,
    pub profit: Option<f64>,
}

/// Which day a Unix time falls on, counted from 1 January 1970, a Thursday. `offset` is how many
/// seconds local time is ahead.
pub fn day(time: u64, offset: i64) -> i64 {
    time.cast_signed().saturating_add(offset).div_euclid(24 * 60 * 60)
}

/// The last days, today last. A session counts for the day it started.
pub fn by_day<'a>(
    sessions: impl IntoIterator<Item = &'a Summary>,
    now: u64,
    offset: i64,
) -> [Day; DAYS] {
    let mut days = [Day::default(); DAYS];
    let first = day(now, offset) - (DAYS as i64 - 1);
    for session in sessions {
        let index = usize::try_from(day(session.started, offset) - first).ok();
        let Some(day) = index.and_then(|i| days.get_mut(i)) else { continue };
        day.maps += session.maps;
        day.map_seconds += session.map_seconds;
        if let Some(profit) = session.profit {
            *day.profit.get_or_insert_default() += profit;
        }
    }
    days
}

pub struct Session {
    log: PathBuf,
    offset: u64,
    /// The game's own id of the area the player is in, towns included.
    pub area: Option<String>,
    /// Newest last.
    runs: Vec<Run>,
    /// Index of the run the player is in, and the log time they entered.
    current: Option<(usize, u32)>,
    /// The time of the last line in the log.
    last: u32,
    /// Everything the log told, and the one the player is in.
    visits: Vec<Visit>,
    visit: Option<usize>,
    pub started: Instant,
    started_at: u64,
    profit: Profit,
    /// As it was before the last stash reading, in case that turns out to be another tab.
    profit_before: Profit,
    pub gold: Option<Gain>,
    /// In levels, so 0.5 is half of an XP bar.
    pub xp: Option<Gain>,
    /// Levels each character near the player gained since the last XP reading.
    /// Time spent in each map when gold and XP were last read.
    gold_times: Vec<Duration>,
    xp_times: Vec<Duration>,
    level_ups: HashMap<String, u32>,
    /// The last level logged for each character, party members included.
    pub levels: BTreeMap<String, u32>,
    /// The class or ascendancy of those characters.
    pub classes: HashMap<String, String>,
}

impl Session {
    pub fn new(log: PathBuf) -> Self {
        let offset = log.metadata().map_or(0, |m| m.len()).saturating_sub(LOOKBACK);
        let mut session = Self {
            log,
            offset,
            area: None,
            runs: Vec::new(),
            current: None,
            last: 0,
            visits: Vec::new(),
            visit: None,
            started: Instant::now(),
            started_at: unix_time(),
            profit: Profit::default(),
            profit_before: Profit::default(),
            gold: None,
            xp: None,
            gold_times: Vec::new(),
            xp_times: Vec::new(),
            level_ups: HashMap::new(),
            levels: BTreeMap::new(),
            classes: HashMap::new(),
        };
        // If this fails, the panel's next `update` reports it.
        let _ = session.update();
        session.reset();
        session
    }

    pub fn log(&self) -> &PathBuf {
        &self.log
    }

    /// Forgets everything except the area the player is in now.
    pub fn reset(&mut self) {
        let current = self.current.map(|(i, since)| (self.runs.swap_remove(i), since));
        self.runs.clear();
        self.current = current.map(|(run, since)| {
            self.runs.push(Run { time: Duration::ZERO, xp: None, points: None, gold: None, ..run });
            (0, since)
        });
        self.started = Instant::now();
        (self.gold, self.xp) = (None, None);
        self.level_ups.clear();
        self.started_at = unix_time();
        // What the stash holds now is where the next session starts.
        let tabs = std::mem::take(&mut self.profit.tabs);
        let tabs = tabs.into_iter().map(|(name, (stacks, _))| (name, (stacks, 0))).collect();
        self.profit = Profit { tabs, ..Profit::default() };
        self.profit_before = self.profit.clone();
    }

    /// The first map starts the session. The log may be read some time after the player entered it.
    fn begin(&mut self, ago: Duration) {
        let now = Instant::now();
        self.started = now.checked_sub(ago).unwrap_or(now);
        self.started_at = unix_time().saturating_sub(ago.as_secs());
        // What happened in the hideout before is not part of it.
        for gain in [&mut self.gold, &mut self.xp].into_iter().flatten() {
            gain.last.0 = self.started;
            gain.first = gain.last;
        }
    }

    /// Whether there was a map yet.
    pub fn begun(&self) -> bool {
        !self.runs.is_empty()
    }

    pub fn record_stash(&mut self, tab: &str, stacks: &[Stack]) {
        self.profit_before = self.profit.clone();
        self.profit.record(tab, stacks, self.runs.len());
    }

    /// Corrects the last `record_stash`: it was of this tab instead.
    pub fn correct_stash(&mut self, tab: &str, stacks: &[Stack]) {
        self.profit = self.profit_before.clone();
        self.profit.record(tab, stacks, self.runs.len());
    }

    pub fn profit(&self) -> Option<f64> {
        self.profit.total
    }

    /// `now` is the system's tick count.
    pub fn summary(&self, now: u32) -> Summary {
        Summary {
            started: self.started_at,
            seconds: self.started.elapsed().as_secs(),
            maps: self.runs.len(),
            map_seconds: self.runs(now).map(|(_, time, _)| time.as_secs()).sum(),
            xp_per_hour: self.xp.and_then(|gain| gain.per_hour()),
            gold_per_hour: self.gold.and_then(|gain| gain.per_hour()),
            profit: self.profit.total,
        }
    }

    /// The run the player is in, or the last one if they are in town. As in `runs`.
    pub fn latest(&self, now: u32) -> Option<(&Run, Duration, Option<f64>)> {
        let newest = self.runs.len().checked_sub(1)?;
        let index = self.current.map_or(newest, |(index, _)| index);
        self.runs(now).nth(newest - index)
    }

    /// Adds what was read from the screen: the gold owned and how full the XP bar is, 0 to 1.
    /// `player` is the name of the player's character, empty if unknown, and `level` its level or 0.
    pub fn record(
        &mut self,
        at: Instant,
        gold: Option<u64>,
        xp: Option<f64>,
        player: &str,
        level: u32,
        now: u32,
    ) {
        let mut times: Vec<_> = self.runs(now).map(|(_, time, _)| time).collect();
        times.reverse();
        if let Some(gold) = gold {
            let gained = self.gold.map_or(0.0, |before| gold as f64 - before.last.1);
            // Less gold than before was spent, which says nothing about the maps.
            if gained > 0.0 {
                divide(&mut self.runs, &times, &self.gold_times, gained, |run| &mut run.gold);
            }
            self.gold_times.clone_from(&times);
            Gain::record(&mut self.gold, at, gold as f64);
        }
        if let Some(xp) = xp {
            let before = self.xp.map_or(xp, |gain| gain.last.1);
            let mut gained = xp - before.rem_euclid(1.0);
            if self.xp.is_some() && !player.is_empty() {
                gained += f64::from(self.level_ups.get(player).copied().unwrap_or(0));
            } else if gained < 0.0 {
                // Dying also empties the bar, so a level only counts if the log has it. It may be a
                // party member's, so without a name one is missed if the bar ends up fuller.
                gained += f64::from(self.level_ups.values().copied().max().unwrap_or(0));
            }
            self.level_ups.clear();
            if self.xp.is_some() {
                if level > 0 {
                    // From readings before the level was known.
                    let whole = total_xp(f64::from(level + 1)) - total_xp(f64::from(level));
                    for run in self.runs.iter_mut().filter(|run| run.points.is_none()) {
                        let points = |xp: Share| Share { amount: xp.amount * whole, guess: true };
                        run.points = run.xp.map(points);
                    }
                }
                divide(&mut self.runs, &times, &self.xp_times, gained, |run| &mut run.xp);
                if level > 0 {
                    let at = f64::from(level) + xp;
                    let points = total_xp(at) - total_xp(at - gained);
                    divide(&mut self.runs, &times, &self.xp_times, points, |run| &mut run.points);
                }
            }
            self.xp_times = times;
            Gain::record(&mut self.xp, at, before + gained);
        }
    }

    /// Reads what the game logged since the last call.
    pub fn update(&mut self) -> std::io::Result<()> {
        let mut file = File::open(&self.log)?;
        if file.metadata()?.len() < self.offset {
            self.offset = 0;
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        // The game may be in the middle of writing the last line; leave that for next time.
        let complete = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        self.offset += complete as u64;
        let before = self.runs.len();
        for line in String::from_utf8_lossy(&bytes[..complete]).lines() {
            self.apply(line);
        }
        if self.runs.len() != before {
            let newest = self.runs.last().map(|run| (&run.area, &run.name, run.level));
            crate::log!(
                "session: {} maps after {complete} bytes of game log, newest {newest:?}",
                self.runs.len()
            );
        }
        Ok(())
    }

    fn apply(&mut self, line: &str) {
        // The game started again. The player stayed at least until the last thing it logged.
        if line.ends_with("***** LOG FILE OPENING *****") {
            self.leave(self.last);
            self.area = None;
            return;
        }
        // "2025/09/11 18:24:17 167845515 2caa1afc [DEBUG Client 438888] Generating level 16 ..."
        let Some((head, message)) = line.split_once("] ") else { return };
        let Some(time) = head.split(' ').nth(2).and_then(|t| t.parse().ok()) else { return };
        self.last = time;

        if let Some(rest) = message.strip_prefix("Generating level ") {
            self.leave(time);
            let at = local_seconds(head).unwrap_or_default();
            let mut parts = rest.split(' ');
            let level = parts.next().and_then(|l| l.parse().ok()).unwrap_or(0);
            let area = parts.nth(1).unwrap_or_default().trim_matches('"');
            let seed = parts.next_back().unwrap_or_default();
            self.area = Some(area.to_owned());
            // "G1_town", but "G_Endgame_Town".
            if area.to_ascii_lowercase().ends_with("_town") || area.starts_with("Hideout") {
                return;
            }
            let same = self.runs.iter().position(|r| r.area == area && r.seed == seed);
            if self.runs.is_empty() {
                self.begin(elapsed(time, ticks()));
            }
            let index = same.unwrap_or_else(|| {
                self.runs.push(Run {
                    area: area.to_owned(),
                    seed: seed.to_owned(),
                    name: area.to_owned(),
                    level,
                    time: Duration::ZERO,
                    xp: None,
                    points: None,
                    gold: None,
                });
                self.runs.len() - 1
            });
            self.current = Some((index, time));
            let same = self.visits.iter().position(|v| v.area == area && v.seed == seed);
            let index = same.unwrap_or_else(|| {
                self.visits.push(Visit {
                    area: area.to_owned(),
                    seed: seed.to_owned(),
                    name: area.to_owned(),
                    level,
                    entered: at,
                    left: at,
                    time: Duration::ZERO,
                    deaths: HashMap::new(),
                });
                self.visits.len() - 1
            });
            self.visits[index].left = at;
            self.visit = Some(index);
        } else if let Some(name) = message.strip_prefix("[SCENE] Set Source [") {
            match name.trim_end().trim_end_matches(']') {
                "(null)" => {}
                // The login screen.
                "(unknown)" => {
                    self.leave(time);
                    self.area = None;
                }
                name => {
                    if let Some((index, _)) = self.current {
                        self.runs[index].name = name.to_owned();
                    }
                    if let Some(index) = self.visit {
                        self.visits[index].name = name.to_owned();
                    }
                }
            }
        } else if let Some(name) = message
            .strip_prefix(": ")
            .and_then(|text| text.trim_end().strip_suffix(" has been slain."))
        {
            if let Some(index) = self.visit {
                *self.visits[index].deaths.entry(name.to_owned()).or_default() += 1;
            }
        } else if let Some((who, level)) =
            message.strip_prefix(": ").and_then(|text| text.split_once(" is now level "))
            && let Some((name, class)) = who.rsplit_once(" (")
            && let Ok(level) = level.trim_end().parse()
        {
            *self.level_ups.entry(name.to_owned()).or_default() += 1;
            self.levels.insert(name.to_owned(), level);
            self.classes.insert(name.to_owned(), class.trim_end_matches(')').to_owned());
        }
    }

    fn leave(&mut self, now: u32) {
        if let Some((index, since)) = self.current.take() {
            let time = elapsed(since, now);
            self.runs[index].time += time;
            if let Some(index) = self.visit.take() {
                let visit = &mut self.visits[index];
                visit.time += time;
                // Until now this was when the player entered it last.
                visit.left += time.as_secs();
            }
        }
    }

    /// All areas in the log except the campaign, for the history. `player` is as in `record`, `now`
    /// as in `runs`.
    pub fn played(&self, player: &str, now: u32) -> Vec<Map> {
        let runs: HashMap<_, _> =
            self.runs.iter().map(|run| ((&run.area, &run.seed), run)).collect();
        let visits = self.visits.iter().enumerate();
        visits
            .filter(|(_, visit)| !crate::guide::in_campaign(&visit.area))
            .map(|(i, visit)| {
                let running = self.current.filter(|_| self.visit == Some(i));
                let running = running.map_or(Duration::ZERO, |(_, since)| elapsed(since, now));
                let run = runs.get(&(&visit.area, &visit.seed));
                Map {
                    area: visit.area.clone(),
                    seed: visit.seed.clone(),
                    name: visit.name.clone(),
                    level: visit.level,
                    entered: visit.entered,
                    left: visit.left + running.as_secs(),
                    seconds: (visit.time + running).as_secs(),
                    deaths: (!player.is_empty())
                        .then(|| visit.deaths.get(player).copied().unwrap_or(0)),
                    xp: run.and_then(|run| run.points),
                    gold: run.and_then(|run| run.gold),
                    ..Map::default()
                }
            })
            .collect()
    }

    /// Runs with their time so far and their share of the profit, newest first.
    /// `now` is the system's tick count.
    pub fn runs(&self, now: u32) -> impl ExactSizeIterator<Item = (&Run, Duration, Option<f64>)> {
        self.runs.iter().enumerate().rev().map(move |(i, run)| {
            let running = self.current.filter(|(index, _)| *index == i);
            let time = run.time + running.map_or(Duration::ZERO, |(_, since)| elapsed(since, now));
            (run, time, self.profit.by_run.get(&i).copied())
        })
    }
}

/// The share of full XP that monsters of an area give, 0 to 1, as the lowest and highest it can be.
///
/// The formula was measured in Path of Exile 2. The first game also counts monsters above level 70
/// as lower, and cuts XP from character level 95. Nobody has confirmed either for this game, so
/// there the result is a range.
pub fn xp_share(player: u32, area: u32) -> (f64, f64) {
    let (level, area_level) = (f64::from(player), f64::from(area));
    let share = |monster: f64| {
        let safe = f64::from(3 + player / 16);
        let excess = ((level - monster).abs() - safe).max(0.0);
        ((level + 5.0) / (level + 5.0 + excess.powf(2.5))).powf(1.3).max(0.01)
    };
    let measured = share(area_level);
    let monster = match area {
        71.. => -0.03 * area_level * area_level + 5.17 * area_level - 144.9,
        _ => area_level,
    };
    let first_game = share(monster) / (1.0 + 0.1 * f64::from(player.saturating_sub(94)));
    (measured.min(first_game), measured.max(first_game))
}

/// Turns the start of a log line, "2025/09/11 18:24:17 ...", into seconds since 1970.
fn local_seconds(head: &str) -> Option<u64> {
    let mut parts = head.split(['/', ' ', ':']).map(|part| part.parse::<u64>().ok());
    let mut next = || parts.next().flatten();
    let (year, month, day) = (next()?, next()?, next()?);
    let (hour, minute, second) = (next()?, next()?, next()?);
    if year < 1970 || !(1..=12).contains(&month) {
        return None;
    }
    // Years that start in March have their leap day last.
    let (year, month) = if month < 3 { (year - 1, month + 9) } else { (year, month - 3) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day;
    Some((days - 719_469) * 24 * 60 * 60 + hour * 3600 + minute * 60 + second)
}

/// Log times are milliseconds since Windows started, and wrap around after 49 days. Lines can also be
/// a moment out of order, which is no time at all.
fn elapsed(from: u32, to: u32) -> Duration {
    let millis = to.wrapping_sub(from);
    Duration::from_millis(if millis > u32::MAX / 2 { 0 } else { millis.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(lines: &[&str]) -> Session {
        let mut session = Session::new(PathBuf::from("no such file"));
        for line in lines {
            session.apply(line);
        }
        session
    }

    fn times(session: &Session, now: u32) -> Vec<(String, u64)> {
        session.runs(now).map(|(run, time, _)| (run.name.clone(), time.as_secs())).collect()
    }

    #[test]
    fn times_maps_and_pauses_in_hideout() {
        let mut s = session(&[
            "2026/04/26 09:28:47 ***** LOG FILE OPENING *****",
            r#"2026/04/26 09:00:00 1000 2caa22d2 [DEBUG Client 1] Generating level 79 area "MapBluff" with seed 7"#,
            "2026/04/26 09:00:00 1500 7fbd122e [INFO Client 1] [SCENE] Set Source [(null)]",
            "2026/04/26 09:00:00 1500 7fbd122e [INFO Client 1] [SCENE] Set Source [Bluff]",
            r#"2026/04/26 09:01:00 61000 2caa22d2 [DEBUG Client 1] Generating level 65 area "HideoutFelled" with seed 1"#,
            "2026/04/26 09:01:00 61500 7fbd122e [INFO Client 1] [SCENE] Set Source [Felled Hideout]",
            r#"2026/04/26 09:05:00 301000 2caa22d2 [DEBUG Client 1] Generating level 79 area "MapBluff" with seed 7"#,
            r#"2026/04/26 09:05:30 331000 aaaa [INFO Client 1] #Someone: Generating level 1 area "MapFake" with seed 1"#,
            r#"2026/04/26 09:06:00 361000 2caa22d2 [DEBUG Client 1] Generating level 80 area "MapBluff" with seed 8"#,
            "2026/04/26 09:06:00 361000 7fbd122e [INFO Client 1] [SCENE] Set Source [Bluff]",
        ]);
        assert_eq!(times(&s, 371_000), [("Bluff".into(), 10), ("Bluff".into(), 120)]);
        assert_eq!(s.latest(371_000).unwrap().1.as_secs(), 10);
        s.reset();
        assert_eq!(times(&s, 371_000), [("Bluff".into(), 10)]);
        s.apply(
            "2026/04/26 09:07:00 421000 7fbd122e [INFO Client 1] [SCENE] Set Source [(unknown)]",
        );
        assert_eq!(times(&s, 999_000), [("Bluff".into(), 60)]);
    }

    #[test]
    fn stops_the_clock_when_the_game_was_closed_in_a_map() {
        let s = session(&[
            r#"2026/04/26 09:00:00 1000 2caa22d2 [DEBUG Client 1] Generating level 79 area "MapBluff" with seed 7"#,
            "2026/04/26 09:05:00 301000 2caa22d2 [INFO Client 1] : Hero has been slain.",
            "2026/04/27 09:28:47 ***** LOG FILE OPENING *****",
        ]);
        // Up to the last thing the game logged.
        assert_eq!(times(&s, 90_000_000), [("MapBluff".into(), 300)]);
        assert_eq!(s.played("", 90_000_000)[0].seconds, 300);
    }

    #[test]
    fn takes_no_town_for_a_map() {
        let s = session(&[
            r#"2026/04/26 09:00:00 1000 x [DEBUG Client 1] Generating level 65 area "G_Endgame_Town" with seed 1"#,
            r#"2026/04/26 09:01:00 61000 x [DEBUG Client 1] Generating level 65 area "G1_town" with seed 1"#,
        ]);
        assert!(!s.begun() && s.played("", 99_000).is_empty());
    }

    #[test]
    fn counts_xp_gained_before_the_level_was_known() {
        let mut s = session(&[
            r#"2026/04/26 09:00:00 0 x [DEBUG Client 1] Generating level 79 area "MapBluff" with seed 7"#,
        ]);
        for (xp, level, now) in [(0.1, 0, 20_000), (0.4, 0, 40_000), (0.45, 80, 60_000)] {
            s.record(Instant::now(), None, Some(xp), "Hero", level, now);
        }
        let points = s.runs(60_000).next().unwrap().0.points.unwrap().amount;
        let wanted = (total_xp(81.0) - total_xp(80.0)) * 0.35;
        assert!((points / wanted - 1.0).abs() < 1e-6, "{points} {wanted}");
    }

    #[test]
    fn adds_up_days_in_local_time() {
        const HOUR: u64 = 60 * 60;
        let session = |started, maps, profit| Summary {
            started,
            seconds: 0,
            maps,
            map_seconds: 60,
            xp_per_hour: None,
            gold_per_hour: None,
            profit,
        };
        let now = 100 * 24 * HOUR + 2 * HOUR;
        let sessions = [
            session(now - HOUR, 1, None),
            session(now - 3 * HOUR, 2, Some(1.5)),
            session(now - 5 * HOUR, 4, Some(-0.5)),
            session(now - 40 * 24 * HOUR, 8, None),
        ];
        let days = by_day(&sessions, now, 0);
        assert_eq!((days[DAYS - 1].maps, days[DAYS - 2].maps), (1, 6));
        assert_eq!((days[DAYS - 1].profit, days[DAYS - 2].profit), (None, Some(1.0)));
        assert_eq!(days.iter().map(|day| day.maps).sum::<usize>(), 7);
        // Two hours ahead, the middle one also falls on today.
        assert_eq!(by_day(&sessions, now, 2 * HOUR as i64)[DAYS - 1].maps, 3);
    }

    #[test]
    fn measures_gains_per_hour() {
        let mut s = session(&[]);
        let start = Instant::now();
        let minutes = |m: u64| start + Duration::from_secs(m * 60);
        s.record(start, Some(1000), Some(0.5), "", 0, 0);
        assert_eq!(s.gold.unwrap().per_hour(), None);
        // Dying costs XP.
        s.record(minutes(10), None, Some(0.4), "", 0, 0);
        assert!((s.xp.unwrap().total() + 0.1).abs() < 1e-9);
        s.apply("2026/04/26 09:00:00 1 x [INFO Client 1] : Hero (Witch) is now level 80");
        s.record(minutes(30), Some(4000), Some(0.25), "", 0, 0);
        assert!((s.xp.unwrap().total() - 0.75).abs() < 1e-9);
        assert!((s.xp.unwrap().per_hour().unwrap() - 1.5).abs() < 1e-9);
        assert_eq!(s.gold.unwrap().per_hour(), Some(6000.0));
        s.reset();
        assert!(s.gold.is_none() && s.xp.is_none());
    }

    #[test]
    fn counts_only_the_players_own_levels() {
        let mut s = session(&[]);
        let level_up = |s: &mut Session, name: &str, level: u32| {
            s.apply(&format!(
                "2026/04/26 09:00:00 1 x [INFO Client 1] : {name} (Witch) is now level {level}"
            ));
        };
        // From before the first reading, so not a gain.
        level_up(&mut s, "Hero", 79);
        s.record(Instant::now(), None, Some(0.2), "Hero", 0, 0);
        assert_eq!(s.xp.unwrap().total(), 0.0);
        level_up(&mut s, "Hero", 80);
        level_up(&mut s, "Friend", 90);
        level_up(&mut s, "Friend", 91);
        s.record(Instant::now(), None, Some(0.3), "Hero", 0, 0);
        assert!((s.xp.unwrap().total() - 1.1).abs() < 1e-9);
        // A death while a friend gains a level.
        level_up(&mut s, "Friend", 92);
        s.record(Instant::now(), None, Some(0.2), "Hero", 0, 0);
        assert!((s.xp.unwrap().total() - 1.0).abs() < 1e-9);
        s.reset();
        assert_eq!(s.levels, BTreeMap::from([("Friend".into(), 92), ("Hero".into(), 80)]));
    }

    #[test]
    fn knows_the_newest_class_of_each_character() {
        let mut s = session(&[]);
        for who in ["Hero (Duelist)", "Friend (Witch)", "Hero (Master at Arms)"] {
            s.apply(&format!("2026/04/26 09:00:00 1 x [INFO Client 1] : {who} is now level 40"));
        }
        assert_eq!(s.classes["Hero"], "Master at Arms");
        assert_eq!(s.classes["Friend"], "Witch");
    }

    #[test]
    fn estimates_the_xp_penalty() {
        let percent = |player, area| {
            let (low, high) = xp_share(player, area);
            ((low * 100.0).round(), (high * 100.0).round())
        };
        assert_eq!(percent(90, 65), (3.0, 3.0));
        assert_eq!(percent(70, 70), (100.0, 100.0));
        // Monsters far above the player are penalised too.
        assert!(percent(20, 40).1 < 10.0);
        // Both ends as published for Path of Exile 2 on exiledb.com.
        assert_eq!(percent(90, 80), (51.0, 93.0));
        assert_eq!(percent(100, 1), (1.0, 1.0));
    }

    #[test]
    fn shares_profit_between_maps() {
        let stacks = |count, divine| {
            let price = Some(crate::trade::ExchangePrice { divine, exalted: 0.0 });
            [Stack { name: "Orb".into(), count, price, trend: None }]
        };
        let enter = |s: &mut Session, seed: u32| {
            s.apply(&format!(
                r#"2026/04/26 09:00:00 {seed}000 x [DEBUG Client 1] Generating level 79 area "MapA" with seed {seed}"#
            ));
        };
        let profits = |s: &Session| s.runs(9000).map(|(.., profit)| profit).collect::<Vec<_>>();
        let mut s = session(&[]);
        enter(&mut s, 1);
        s.record_stash("Currency", &stacks(10, 1.0));
        assert_eq!((s.profit(), profits(&s)), (None, vec![None]));
        enter(&mut s, 2);
        enter(&mut s, 3);
        // Four more, at the new price. The old ten getting dearer is no profit.
        s.record_stash("Currency", &stacks(14, 2.0));
        assert_eq!((s.profit(), profits(&s)), (Some(8.0), vec![Some(4.0), Some(4.0), None]));
        // It was another tab, so nothing was gained yet.
        s.correct_stash("Currency 2", &stacks(14, 2.0));
        assert_eq!((s.profit(), profits(&s)), (None, vec![None, None, None]));
        s.record_stash("Currency 2", &stacks(15, 2.0));
        assert_eq!(s.profit(), Some(2.0));

        let mut history = Vec::new();
        remember(&mut history, s.summary(9000));
        remember(&mut history, s.summary(9000));
        assert_eq!((history.len(), history[0].maps, history[0].profit), (1, 3, Some(2.0)));
        s.reset();
        s.record_stash("Currency 2", &stacks(16, 2.0));
        assert_eq!(s.profit(), Some(2.0));
    }

    #[test]
    fn tells_what_was_played() {
        let mut s = session(&[
            r#"2026/04/26 09:00:00 1000 x [DEBUG Client 1] Generating level 1 area "G1_1" with seed 5"#,
            r#"2026/04/26 09:00:10 11000 x [DEBUG Client 1] Generating level 79 area "MapBluff" with seed 7"#,
            "2026/04/26 09:00:11 12000 x [INFO Client 1] [SCENE] Set Source [Bluff]",
            "2026/04/26 09:00:20 21000 x [INFO Client 1] : Hero has been slain.",
            "2026/04/26 09:00:20 21000 x [INFO Client 1] : Friend has been slain.",
            "2026/04/26 09:00:20 21000 x [INFO Client 1] #Fake: Hero has been slain.",
            r#"2026/04/26 09:01:10 71000 x [DEBUG Client 1] Generating level 65 area "HideoutFelled" with seed 1"#,
            "2026/04/26 09:01:20 81000 x [INFO Client 1] : Hero has been slain.",
        ]);
        let facts = |s: &Session, player| {
            let played = s.played(player, 191_000);
            assert_eq!((played.len(), played[0].name.as_str()), (1, "Bluff"));
            (played[0].seconds, played[0].left - played[0].entered, played[0].deaths)
        };
        assert_eq!(facts(&s, "Hero"), (60, 60, Some(1)));
        assert_eq!(facts(&s, ""), (60, 60, None));
        // Going back in continues it, and a new session does not cut it short.
        s.apply(r#"2026/04/26 09:02:10 131000 x [DEBUG Client 1] Generating level 79 area "MapBluff" with seed 7"#);
        s.reset();
        assert_eq!(facts(&s, "Hero"), (120, 180, Some(1)));
        s.apply(r#"2026/04/26 09:03:10 191000 x [DEBUG Client 1] Generating level 65 area "HideoutFelled" with seed 1"#);
        assert_eq!(facts(&s, "Hero"), (120, 180, Some(1)));
    }

    #[test]
    fn knows_the_date() {
        let day = 24 * 60 * 60;
        assert_eq!(local_seconds("1970/01/01 00:00:00 1 x"), Some(0));
        assert_eq!(local_seconds("2024/02/29 00:00:01 1 x"), Some(19_782 * day + 1));
        assert_eq!(local_seconds("2024/03/01 01:02:03 1 x"), Some(19_783 * day + 3723));
        assert_eq!(local_seconds("no date"), None);
    }

    #[test]
    fn turns_levels_into_xp() {
        let mut s = session(&[
            r#"2026/04/26 09:00:00 0 x [DEBUG Client 1] Generating level 79 area "MapA" with seed 1"#,
        ]);
        let read = |s: &mut Session, xp, level, at| {
            s.record(Instant::now(), None, Some(xp), "Hero", level, at);
            s.runs[0].points.map(|share| share.amount.round())
        };
        assert_eq!(read(&mut s, 0.5, 90, 100_000), None);
        // Level 90 takes 160,890,604 XP.
        assert_eq!(read(&mut s, 0.75, 90, 200_000), Some(40_222_651.0));
        s.apply("2026/04/26 09:00:00 1 x [INFO Client 1] : Hero (Witch) is now level 91");
        // The last quarter of level 90 and a fifth of level 91, which takes 173,648,795.
        assert_eq!(read(&mut s, 0.2, 91, 300_000), Some(80_445_302.0 + 34_729_759.0));
        // Dying costs XP.
        assert_eq!(read(&mut s, 0.0, 91, 400_000), Some(80_445_302.0));
        assert_eq!((total_xp(100.0), total_xp(100.9)), (4_250_334_444.0, 4_250_334_444.0));
    }

    #[test]
    fn survives_tick_wraparound() {
        assert_eq!(elapsed(u32::MAX - 999, 1000), Duration::from_secs(2));
    }

    #[test]
    fn reads_only_new_complete_lines() {
        let path = std::env::temp_dir().join(format!("poe2-lens-{}.txt", std::process::id()));
        let line = |tick, area| {
            format!(
                "2026/04/26 09:00:00 {tick} x [DEBUG Client 1] Generating level 1 area \"{area}\" with seed 1\n"
            )
        };
        std::fs::write(&path, line(0, "MapA") + &line(1000, "MapB")).unwrap();
        let mut s = Session::new(path.clone());
        assert_eq!(times(&s, 3000), [("MapB".into(), 2)]);
        let next = line(4000, "MapC");
        let text = std::fs::read_to_string(&path).unwrap() + &next;
        std::fs::write(&path, &text[..text.len() - 5]).unwrap();
        s.update().unwrap();
        assert_eq!(s.runs(4000).len(), 1);
        std::fs::write(&path, &text).unwrap();
        s.update().unwrap();
        assert_eq!(times(&s, 5000), [("MapC".into(), 1), ("MapB".into(), 3)]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn starts_with_the_first_map() {
        let minute = Duration::from_secs(60);
        let enter = |area: &str, at: u32| {
            format!(
                r#"2026/04/26 09:00:00 {at} 2caa22d2 [DEBUG Client 1] Generating level 79 area "{area}" with seed 1"#
            )
        };
        let mut s = session(&[&enter("HideoutFelled", 0)]);
        let earlier = s.started.checked_sub(60 * minute).unwrap();
        s.started = earlier;
        s.record(earlier, Some(5000), None, "", 0, 0);
        s.record(earlier + minute, Some(1000), None, "", 0, 0);
        assert!(!s.begun());
        // Entered 2 minutes ago, but only read now.
        s.apply(&enter("MapA", ticks().wrapping_sub(120_000)));
        assert!(s.begun());
        assert_eq!(s.started.elapsed().as_secs() / 10, 12);
        s.record(Instant::now(), Some(1500), None, "", 0, ticks());
        let gold = s.gold.unwrap();
        assert_eq!((gold.total(), gold.per_hour().unwrap().round() / 100.0), (500.0, 150.0));
        // The next map belongs to the same session.
        s.apply(&enter("MapB", ticks()));
        assert_eq!(s.started.elapsed().as_secs() / 10, 12);
    }

    #[test]
    fn divides_gains_between_maps() {
        let enter = |area: &str, seed: u32, at: u32| {
            format!(
                r#"2026/04/26 09:00:00 {at} 2caa22d2 [DEBUG Client 1] Generating level 79 area "{area}" with seed {seed}"#
            )
        };
        let mut s = session(&[&enter("MapA", 1, 0)]);
        let read = |s: &mut Session, gold, xp, at| {
            s.record(Instant::now(), Some(gold), Some(xp), "", 0, at);
        };
        let gains = |s: &Session| -> Vec<_> {
            let share = |share: Option<Share>| share.map(|s| (s.amount.round() as i64, s.guess));
            let mut runs: Vec<_> =
                s.runs.iter().map(|run| (share(run.gold), run.xp.map(|x| x.guess))).collect();
            runs.reverse();
            runs
        };
        read(&mut s, 1000, 0.1, 0);
        assert_eq!(gains(&s), [(None, None)]);
        read(&mut s, 1500, 0.2, 100_000);
        assert_eq!(gains(&s), [(Some((500, false)), Some(false))]);
        // 5 seconds to walk out, then gold spent in the hideout, then a whole map.
        s.apply(&enter("HideoutFelled", 1, 105_000));
        read(&mut s, 200, 0.2, 200_000);
        s.apply(&enter("MapB", 2, 300_000));
        read(&mut s, 900, 0.3, 400_000);
        assert_eq!(gains(&s)[0], (Some((700, false)), Some(false)));
        assert_eq!(gains(&s)[1], (Some((500, false)), Some(false)));
        s.apply(&enter("MapC", 3, 500_000));
        s.apply(&enter("MapD", 4, 900_000));
        read(&mut s, 1700, 0.4, 1_000_000);
        // 100 s more in the second map, 400 s in the third, 100 s in the fourth.
        let gold: Vec<_> = gains(&s).into_iter().map(|(gold, _)| gold.unwrap()).collect();
        assert_eq!(gold, [(133, true), (533, true), (833, true), (500, false)]);
        s.reset();
        assert_eq!(gains(&s), [(None, None)]);
    }
}
