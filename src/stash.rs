//! What each stash tab held when it was last read, kept on disk per league.
use crate::trade::ExchangePrice;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

/// Whether the app deals with the stash, and the profit that is worked out from it. Off until GGG
/// offers an official way to read a Path of Exile 2 stash.
pub const ON: bool = false;

const FILE: &str = "stash.json";
const WORTH_FILE: &str = "stash-worth.json";
const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stack {
    pub name: String,
    pub count: u32,
    /// For one item. `None` if the currency exchange does not trade it.
    pub price: Option<ExchangePrice>,
    /// Price change over 7 days, in percent.
    #[serde(default)]
    pub trend: Option<f64>,
}

impl Stack {
    pub fn value(&self) -> ExchangePrice {
        self.price.unwrap_or_default() * f64::from(self.count)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Tab {
    pub stacks: Vec<Stack>,
    /// Unix time and total value of each reading in the day before the newest, oldest first.
    history: Vec<(u64, ExchangePrice)>,
}

impl Tab {
    pub fn value(&self) -> ExchangePrice {
        self.stacks.iter().map(Stack::value).sum()
    }

    pub fn read_at(&self) -> u64 {
        self.history.last().map_or(0, |(time, _)| *time)
    }

    /// Change in divine orbs over the day before the newest reading.
    pub fn change(&self) -> Option<f64> {
        let [(_, first), .., (_, last)] = self.history[..] else { return None };
        Some(last.divine - first.divine)
    }
}

/// Tabs per league. A second tab of one kind gets a number: "Currency", "Currency 2".
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Tracker(BTreeMap<String, BTreeMap<String, Tab>>);

impl Tracker {
    pub fn load() -> Self {
        crate::load_json(FILE)
    }

    pub fn save(&self) -> anyhow::Result<()> {
        crate::save_json(FILE, self)
    }

    pub fn tabs(&self, league: &str) -> Option<&BTreeMap<String, Tab>> {
        self.0.get(league).filter(|tabs| !tabs.is_empty())
    }

    /// Stores a reading over the tab of this kind that it resembles most. Returns that tab's name
    /// and, if there was one, what it held.
    pub fn record(
        &mut self,
        league: &str,
        kind: &str,
        stacks: Vec<Stack>,
        now: u64,
    ) -> (String, Option<Tab>) {
        let tabs = self.0.entry(league.to_owned()).or_default();
        let name = tabs
            .iter()
            .filter(|(name, _)| is_kind(name, kind))
            .min_by(|a, b| {
                difference(&a.1.stacks, &stacks).total_cmp(&difference(&b.1.stacks, &stacks))
            })
            .map_or(kind, |(name, _)| name)
            .to_owned();
        let replaced = tabs.remove(&name);
        let mut history = replaced.as_ref().map_or(Vec::new(), |tab| tab.history.clone());
        history.retain(|(time, _)| time + DAY > now);
        let mut tab = Tab { stacks, history };
        tab.history.push((now, tab.value()));
        tabs.insert(name.clone(), tab);
        (name, replaced)
    }

    /// The newest reading was of another tab: puts `before` back under `name` and gives the
    /// reading a name of its own, which it returns.
    pub fn separate(&mut self, league: &str, name: &str, before: Tab) -> Option<String> {
        let tabs = self.0.get_mut(league)?;
        let mut tab = tabs.insert(name.to_owned(), before)?;
        // Its history belongs to the other tab.
        tab.history.drain(..tab.history.len() - 1);
        let kind = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
        let new = (2..).map(|i| format!("{kind} {i}")).find(|name| !tabs.contains_key(name))?;
        tabs.insert(new.clone(), tab);
        Some(new)
    }

    pub fn remove(&mut self, league: &str, name: &str) {
        if let Some(tabs) = self.0.get_mut(league) {
            tabs.remove(name);
        }
    }
}

/// What the whole stash was worth at the end of each day it was read, in divine orbs, per league.
/// Days are numbered as in `session::day`.
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Worth(BTreeMap<String, BTreeMap<i64, f64>>);

impl Worth {
    pub fn load() -> Self {
        crate::load_json(WORTH_FILE)
    }

    pub fn save(&self) -> anyhow::Result<()> {
        crate::save_json(WORTH_FILE, self)
    }

    /// Later values of a day replace earlier ones. Without any tab left, the day has no value.
    pub fn record(&mut self, tracker: &Tracker, league: &str, day: i64) {
        let days = self.0.entry(league.to_owned()).or_default();
        match tracker.tabs(league) {
            Some(tabs) => {
                let total: ExchangePrice = tabs.values().map(Tab::value).sum();
                days.insert(day, total.divine);
            }
            None => {
                days.remove(&day);
            }
        }
    }

    /// Oldest first.
    pub fn days(&self, league: &str) -> Vec<(i64, f64)> {
        self.0.get(league).into_iter().flatten().map(|(day, value)| (*day, *value)).collect()
    }
}

fn is_kind(name: &str, kind: &str) -> bool {
    name.strip_prefix(kind).is_some_and(|rest| {
        rest.is_empty() || rest.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok())
    })
}

/// 0 for the same contents, 1 for nothing in common.
fn difference(a: &[Stack], b: &[Stack]) -> f64 {
    let count = |stacks: &[Stack], name: &str| {
        stacks.iter().find(|s| s.name == name).map_or(0.0, |s| f64::from(s.count))
    };
    let names: BTreeSet<&str> = a.iter().chain(b).map(|s| s.name.as_str()).collect();
    let share = |name: &&str| {
        let (a, b) = (count(a, name), count(b, name));
        (a - b).abs() / a.max(b).max(1.0)
    };
    names.iter().map(share).sum::<f64>() / names.len().max(1) as f64
}

pub fn unix_time() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_worth_of_each_day() {
        let stack = |divine| {
            let price = Some(ExchangePrice { divine, exalted: divine * 100.0 });
            vec![Stack { name: "Divine Orb".into(), count: 1, price, trend: None }]
        };
        let (mut tracker, mut worth) = (Tracker::default(), Worth::default());
        tracker.record("A", "Currency", stack(1.0), 1);
        worth.record(&tracker, "A", 10);
        tracker.record("A", "Essence", stack(2.0), 2);
        worth.record(&tracker, "A", 10);
        tracker.record("A", "Currency", stack(5.0), 3);
        worth.record(&tracker, "A", 12);
        assert_eq!(worth.days("A"), [(10, 3.0), (12, 7.0)]);
        tracker.remove("A", "Currency");
        tracker.remove("A", "Essence");
        worth.record(&tracker, "A", 12);
        assert_eq!(worth.days("A"), [(10, 3.0)]);
        assert!(worth.days("B").is_empty());
    }

    #[test]
    fn tracks_change_over_a_day() {
        let stack = |count, divine| {
            let price = Some(ExchangePrice { divine, exalted: divine * 100.0 });
            Stack { name: "Divine Orb".into(), count, price, trend: None }
        };
        let mut tracker = Tracker::default();
        let start = 1_000_000;
        tracker.record("L", "Currency", vec![stack(1, 1.0)], start);
        assert_eq!(tracker.tabs("L").unwrap()["Currency"].change(), None);
        tracker.record("L", "Currency", vec![stack(3, 1.0)], start + 60);
        let unpriced = Stack { price: None, ..stack(9, 0.0) };
        tracker.record("L", "Currency", vec![stack(6, 1.0), unpriced], start + 120);
        assert_eq!(tracker.tabs("L").unwrap()["Currency"].change(), Some(5.0));

        let saved = serde_json::to_vec(&tracker).unwrap();
        let mut tracker: Tracker = serde_json::from_slice(&saved).unwrap();
        tracker.record("L", "Currency", vec![stack(4, 1.0)], start + 60 + DAY);
        let tab = &tracker.tabs("L").unwrap()["Currency"];
        assert_eq!(tab.change(), Some(-2.0));
        assert_eq!((tab.read_at(), tab.value().exalted), (start + 60 + DAY, 400.0));
        assert!(tracker.tabs("Other").is_none());
    }

    #[test]
    fn keeps_tabs_of_one_kind_apart() {
        let stacks = |counts: [u32; 2]| -> Vec<Stack> {
            let price = Some(ExchangePrice { divine: 1.0, exalted: 1.0 });
            let stack =
                |(name, count): (&str, u32)| Stack { name: name.into(), count, price, trend: None };
            ["a", "b"].into_iter().zip(counts).map(stack).collect()
        };
        let mut tracker = Tracker::default();
        let first = tracker.record("L", "Runes", stacks([100, 5]), 1);
        assert_eq!((first.0.as_str(), first.1.is_none()), ("Runes", true));
        tracker.record("L", "Runes, page 2", stacks([1, 1]), 2);
        let (name, before) = tracker.record("L", "Runes", stacks([2, 80]), 3);
        assert_eq!(tracker.separate("L", &name, before.unwrap()).as_deref(), Some("Runes 2"));
        // From now on each reading finds its own tab.
        assert_eq!(tracker.record("L", "Runes", stacks([3, 90]), 4).0, "Runes 2");
        assert_eq!(tracker.record("L", "Runes", stacks([110, 5]), 5).0, "Runes");
        let tabs = tracker.tabs("L").unwrap();
        let changes: Vec<_> = tabs.values().map(Tab::change).collect();
        assert_eq!(changes, [Some(10.0), Some(11.0), None]);
        tracker.remove("L", "Runes");
        assert_eq!(tracker.tabs("L").unwrap().len(), 2);
    }
}
