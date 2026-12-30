//! The league's castles: which faction holds them, and which are being fought over.
use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
pub struct Castle {
    pub faction: Option<String>,
    /// The player who holds it.
    pub account: Option<String>,
    /// An ISO date and time.
    pub captured: Option<String>,
    /// 0 to 1.
    #[serde(default)]
    pub relative_strength: f64,
    /// An object with only the flags that are true.
    #[serde(default)]
    flags: Value,
}

impl Castle {
    pub fn attacked(&self) -> bool {
        self.flags["UnderAttack"] == true
    }

    pub fn destroyed(&self) -> bool {
        self.flags["Destroyed"] == true
    }

    pub fn faction(&self) -> &str {
        self.faction.as_deref().unwrap_or("Nobody")
    }
}

pub fn parse(answer: &Value) -> Result<Vec<Castle>> {
    Ok(Vec::deserialize(&answer["data"])?)
}

/// How many castles a faction holds, and how many of those are under attack and destroyed.
#[derive(Debug, PartialEq)]
pub struct Count<'a> {
    pub faction: &'a str,
    pub held: usize,
    pub attacked: usize,
    pub destroyed: usize,
}

/// The faction with the most castles comes first.
pub fn count(castles: &[Castle]) -> Vec<Count<'_>> {
    let mut counts: Vec<Count> = Vec::new();
    for castle in castles {
        let faction = castle.faction();
        let index = counts.iter().position(|c| c.faction == faction).unwrap_or_else(|| {
            counts.push(Count { faction, held: 0, attacked: 0, destroyed: 0 });
            counts.len() - 1
        });
        let count = &mut counts[index];
        count.held += 1;
        count.attacked += usize::from(castle.attacked());
        count.destroyed += usize::from(castle.destroyed());
    }
    counts.sort_by(|a, b| b.held.cmp(&a.held).then(a.faction.cmp(b.faction)));
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_castles_by_faction() {
        let answer = json!({ "data": [
            { "index": 0, "faction": "Karui", "account": "A#1", "captured": "2026-12-30T04:02:59Z",
              "relative_strength": 0.9, "commanders": 67, "flags": {} },
            { "index": 1, "faction": "Ezomyte", "account": "B#2", "captured": "2026-12-30T04:02:59Z",
              "relative_strength": 1, "flags": { "UnderAttack": true } },
            { "index": 2, "faction": "Ezomyte", "relative_strength": 0, "flags": { "Destroyed": true } },
            { "index": 3, "faction": null },
        ]});
        let castles = parse(&answer).unwrap();
        let count_of =
            |faction, held, attacked, destroyed| Count { faction, held, attacked, destroyed };
        assert_eq!(
            count(&castles),
            [count_of("Ezomyte", 2, 1, 1), count_of("Karui", 1, 0, 0), count_of("Nobody", 1, 0, 0)]
        );
        assert!(parse(&json!({ "error": {} })).is_err());
    }
}
