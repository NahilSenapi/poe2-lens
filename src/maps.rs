//! Every map played, kept across sessions, and their averages.
use crate::session::Share;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const FILE: &str = "maps.json";
/// Shorter visits are listed, but would spoil the averages.
const MIN_TIME: u64 = 60;
/// A longer pause between two maps is not part of playing.
const BREAK: u64 = 30 * 60;
const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Map {
    pub area: String,
    pub seed: String,
    pub name: String,
    pub level: u32,
    /// Seconds since 1970 in local time, as the game's log has it.
    pub entered: u64,
    pub left: u64,
    pub seconds: u64,
    /// `None` if the player's character was not known.
    pub deaths: Option<u32>,
    /// In XP points.
    pub xp: Option<Share>,
    pub gold: Option<Share>,
    /// XP and gold from earlier sessions, which this one adds to.
    #[serde(skip)]
    pub before: [Option<Share>; 2],
}

impl Map {
    fn key(&self) -> (String, String) {
        (self.area.clone(), self.seed.clone())
    }

    /// Side areas, castles and trials are not maps. "Map_" starts the names of campsites.
    fn counts(&self) -> bool {
        let id = self.area.strip_prefix("Map").unwrap_or_default();
        id.starts_with(|c: char| c.is_ascii_uppercase()) && self.seconds >= MIN_TIME
    }
}

fn plus(a: Option<Share>, b: Option<Share>) -> Option<Share> {
    match (a, b) {
        (Some(a), Some(b)) => {
            Some(Share { amount: a.amount + b.amount, guess: a.guess || b.guess })
        }
        _ => a.or(b),
    }
}

#[derive(Default)]
pub struct Maps(Vec<Map>);

impl Maps {
    pub fn load() -> Self {
        let mut maps = Self(crate::load_json(FILE));
        maps.settle();
        maps
    }

    pub fn save(&self) -> anyhow::Result<()> {
        crate::save_json(FILE, &self.0)
    }

    /// The session ends: what the next one reads comes on top.
    pub fn settle(&mut self) {
        for map in &mut self.0 {
            map.before = [map.xp, map.gold];
        }
    }

    /// Adds maps, or updates those already known. The same ones may come any number of times.
    pub fn merge(&mut self, played: Vec<Map>) {
        let mut known: HashMap<_, _> =
            self.0.iter().enumerate().map(|(i, map)| (map.key(), i)).collect();
        for map in played {
            let Some(&i) = known.get(&map.key()) else {
                known.insert(map.key(), self.0.len());
                self.0.push(map);
                continue;
            };
            let old = &mut self.0[i];
            // The game's log may have lost its beginning since.
            *old = Map {
                entered: old.entered.min(map.entered),
                left: old.left.max(map.left),
                seconds: old.seconds.max(map.seconds),
                deaths: old.deaths.max(map.deaths),
                xp: plus(old.before[0], map.xp),
                gold: plus(old.before[1], map.gold),
                before: old.before,
                ..map
            };
        }
    }

    /// Newest first. `days` counts today, whose number is `today`; `None` is all of them.
    pub fn of_days(&self, days: Option<i64>, today: i64) -> Vec<&Map> {
        let recent = |map: &&Map| {
            days.is_none_or(|days| (map.left / DAY).cast_signed() > today.saturating_sub(days))
        };
        let mut maps: Vec<_> = self.0.iter().filter(recent).collect();
        maps.sort_by_key(|map| std::cmp::Reverse((map.left, map.entered)));
        maps
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Averages {
    pub maps: usize,
    pub per_hour: f64,
    pub seconds: u64,
    /// All of them, not an average.
    pub deaths: Option<u32>,
    /// With how many maps it was read in.
    pub xp: Option<(f64, usize)>,
    pub gold: Option<(f64, usize)>,
}

/// `None` without a map that counts.
pub fn averages(maps: &[&Map]) -> Option<Averages> {
    let mut maps: Vec<_> = maps.iter().copied().filter(|map| map.counts()).collect();
    maps.sort_by_key(|map| map.entered);
    let mut played = 0;
    let mut end = 0;
    for map in &maps {
        // One left open overnight and entered again must not count the night.
        let left = map.left.min(map.entered + map.seconds + BREAK);
        let start = if map.entered > end + BREAK { map.entered } else { end };
        played += left.saturating_sub(start);
        end = end.max(left);
    }
    let average = |of: fn(&Map) -> Option<Share>| {
        let read: Vec<_> = maps.iter().filter_map(|map| of(map)).map(|s| s.amount).collect();
        (!read.is_empty()).then(|| (read.iter().sum::<f64>() / read.len() as f64, read.len()))
    };
    Some(Averages {
        maps: maps.len(),
        per_hour: maps.len() as f64 * 3600.0 / played.max(1) as f64,
        seconds: maps.iter().map(|map| map.seconds).sum::<u64>().checked_div(maps.len() as u64)?,
        deaths: maps.iter().filter_map(|map| map.deaths).reduce(|a, b| a + b),
        xp: average(|map| map.xp),
        gold: average(|map| map.gold),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(area: &str, seed: u32, entered: u64, seconds: u64) -> Map {
        Map {
            area: area.to_owned(),
            seed: seed.to_string(),
            entered,
            left: entered + seconds,
            seconds,
            ..Map::default()
        }
    }

    fn share(amount: f64) -> Option<Share> {
        Some(Share { amount, guess: false })
    }

    #[test]
    fn keeps_each_map_once() {
        let mut maps = Maps::default();
        let first = Map { xp: share(10.0), deaths: Some(1), ..map("MapA", 1, 100, 300) };
        maps.merge(vec![first.clone(), map("MapA", 2, 500, 60)]);
        maps.merge(vec![first]);
        assert_eq!((maps.0.len(), maps.0[0].xp), (2, share(10.0)));
        // Another session: its log knows the map, but nothing of the XP read before.
        maps.settle();
        maps.merge(vec![map("MapA", 1, 100, 300)]);
        assert_eq!((maps.0[0].xp, maps.0[0].deaths), (share(10.0), Some(1)));
        // The player goes back in, and the XP is read twice.
        for more in [5.0, 7.0] {
            maps.merge(vec![Map { xp: share(more), ..map("MapA", 1, 100, 400) }]);
        }
        assert_eq!((maps.0[0].xp, maps.0[0].seconds), (share(17.0), 400));
    }

    #[test]
    fn averages_only_what_counts() {
        let hour = 60 * 60;
        let maps = [
            Map { deaths: Some(1), gold: share(300.0), ..map("MapA", 1, DAY + 1000, 600) },
            // Ten minutes in the hideout, then another map.
            Map { deaths: Some(0), ..map("MapB", 2, DAY + 2200, 600) },
            // Hours later.
            Map { gold: share(100.0), ..map("MapC", 3, DAY + 1000 + 9 * hour, 1800) },
            map("MapD", 4, DAY + 1000 + 9 * hour, 59),
            Map { deaths: Some(9), ..map("Map_HildaCampsite", 5, DAY + 2000, 600) },
            Map { gold: share(9e9), ..map("Abyss_Depths1", 6, DAY + 1200, 300) },
        ];
        let found = averages(&maps.iter().collect::<Vec<_>>()).unwrap();
        // 30 minutes with the pause, and 30 minutes later on.
        let expected = Averages {
            maps: 3,
            per_hour: 3.0,
            seconds: 1000,
            deaths: Some(1),
            xp: None,
            gold: Some((200.0, 2)),
        };
        assert_eq!(found, expected);
        assert_eq!(averages(&[]), None);
        // Left open overnight.
        let night = Map { left: DAY + 1000 + 12 * hour, ..map("MapA", 1, DAY + 1000, 1800) };
        assert_eq!(averages(&[&night]).unwrap().per_hour, 1.0);
    }

    #[test]
    fn picks_the_days() {
        let maps = Maps(vec![
            map("MapA", 1, 100 * DAY + 5, 60),
            map("MapB", 2, 94 * DAY + 5, 60),
            map("MapC", 3, 93 * DAY + 5, 60),
        ]);
        let count = |days| maps.of_days(days, 100).len();
        assert_eq!((count(Some(1)), count(Some(7)), count(None)), (1, 2, 3));
        assert_eq!(maps.of_days(None, 100)[0].area, "MapA");
    }
}
