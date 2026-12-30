//! Turns the text the game copies to the clipboard into something searchable.
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const SEPARATOR: &str = "--------";

struct Stat {
    id: String,
    local: bool,
    /// For each number in the text: does it vary per item ("#"), or is it part of the wording?
    rolls: Vec<bool>,
}

impl Stat {
    fn group(&self) -> &str {
        self.id.split('.').next().unwrap_or_default()
    }
}

/// Searchable stats and base types, as published by the trade site.
pub struct Db {
    stats: HashMap<String, Vec<Stat>>,
    types: HashSet<String>,
}

#[derive(Debug, PartialEq)]
pub struct Mod {
    pub text: String,
    /// Trade ids that may mean this mod. Empty: the trade site cannot search for it.
    pub ids: Vec<String>,
    pub value: Option<f64>,
    /// "P1" is a first-tier prefix, "S3" a third-tier suffix. Only known if the game copied it.
    pub tier: Option<String>,
    pub selected: bool,
}

/// A weapon's damage per second, a piece of armour's defence, a waystone's bonus or the sockets.
#[derive(Debug, PartialEq)]
pub struct Total {
    pub label: &'static str,
    /// The trade site's name for it.
    pub id: &'static str,
    pub value: f64,
    pub selected: bool,
}

/// The trade site's name for the number of sockets for runes.
pub const SOCKETS: &str = "rune_sockets";

#[derive(Debug, Default)]
pub struct Item {
    pub name: String,
    pub base: String,
    pub rarity: String,
    /// Trade category such as `accessory.ring`, for classes where the exact base matters little.
    pub category: Option<&'static str>,
    pub exact_base: bool,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    pub corrupted: bool,
    pub gem_level: Option<u32>,
    pub stack: Option<u32>,
    pub totals: Vec<Total>,
    pub mods: Vec<Mod>,
}

impl Item {
    pub fn is_waystone(&self) -> bool {
        self.base.starts_with("Waystone")
    }
}

fn entries(data: &Value) -> impl Iterator<Item = &Value> {
    data["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| group["entries"].as_array())
        .flatten()
}

impl Db {
    pub fn new(stats: &Value, items: &Value) -> Self {
        let mut map: HashMap<String, Vec<Stat>> = HashMap::new();
        for entry in entries(stats) {
            let (Some(id), Some(text)) = (entry["id"].as_str(), entry["text"].as_str()) else {
                continue;
            };
            let global = text.strip_suffix(" (Local)");
            // Notes that the game leaves out.
            let shown = global.unwrap_or(text).trim_end_matches(" (Gold Piles)");
            let (key, numbers) = normalize(shown);
            map.entry(key).or_default().push(Stat {
                id: id.to_owned(),
                local: global.is_some(),
                rolls: numbers.iter().map(Option::is_none).collect(),
            });
        }
        let types =
            entries(items).filter_map(|entry| entry["type"].as_str().map(str::to_owned)).collect();
        Self { stats: map, types }
    }

    /// Magic items and "Superior" items wrap the base type in other words.
    fn base_type(&self, name: &str) -> String {
        if self.types.contains(name) {
            return name.to_owned();
        }
        let padded = format!(" {name} ");
        self.types
            .iter()
            .filter(|base| padded.contains(&format!(" {base} ")))
            .max_by_key(|base| base.len())
            .map_or(name, String::as_str)
            .to_owned()
    }

    fn find(&self, text: &str, group: &str, class: &str) -> Option<(Vec<String>, Option<f64>)> {
        let (key, numbers) = normalize(text);
        // The site lists most stats in one direction only: "10% reduced X" is "-10% increased X".
        let (stats, sign) = [
            (key.clone(), 1.0),
            (key.replace("reduced", "increased"), -1.0),
            (key.replace("increased", "reduced"), -1.0),
            (key.replace("less", "more"), -1.0),
        ]
        .into_iter()
        .find_map(|(key, sign)| Some((self.stats.get(&key)?, sign)))?;

        let wanted =
            if stats.iter().any(|s| s.group() == group) { group } else { stats[0].group() };
        let mut found: Vec<&Stat> = stats.iter().filter(|s| s.group() == wanted).collect();
        let local = is_local(&key, class);
        if found.iter().any(|s| s.local == local) {
            found.retain(|s| s.local == local);
        }

        let rolls: Vec<f64> = numbers
            .iter()
            .zip(&found[0].rolls)
            .filter_map(|(number, rolled)| number.filter(|_| *rolled))
            .collect();
        // "Adds # to #" is searched by its average.
        let value =
            (!rolls.is_empty()).then(|| sign * rolls.iter().sum::<f64>() / rolls.len() as f64);
        Some((found.iter().map(|s| s.id.clone()).collect(), value))
    }
}

/// A local mod changes the item it is on, and has its own trade id.
fn is_local(key: &str, class: &str) -> bool {
    let category = category(class).unwrap_or_default();
    if ["Armour", "Evasion", "Energy Shield", "Block"].iter().any(|word| key.contains(word)) {
        category.starts_with("armour.") && category != "armour.quiver"
    } else {
        category.starts_with("weapon.")
    }
}

/// Classes missing here (jewels, waystones, flasks...) are searched by exact base type.
fn category(class: &str) -> Option<&'static str> {
    Some(match class {
        "Amulets" => "accessory.amulet",
        "Belts" => "accessory.belt",
        "Rings" => "accessory.ring",
        "Body Armours" => "armour.chest",
        "Boots" => "armour.boots",
        "Bucklers" => "armour.buckler",
        "Crest Shields" => "armour.crestshield",
        "Foci" => "armour.focus",
        "Gloves" => "armour.gloves",
        "Helmets" => "armour.helmet",
        "Quivers" => "armour.quiver",
        "Shields" => "armour.shield",
        "Targes" => "armour.targe",
        "Tower Shields" => "armour.towershield",
        "Bows" => "weapon.bow",
        "Claws" => "weapon.claw",
        "Crossbows" => "weapon.crossbow",
        "Daggers" => "weapon.dagger",
        "Flails" => "weapon.flail",
        "One Hand Axes" => "weapon.oneaxe",
        "One Hand Maces" => "weapon.onemace",
        "One Hand Swords" => "weapon.onesword",
        "Quarterstaves" => "weapon.warstaff",
        "Sceptres" => "weapon.sceptre",
        "Spears" => "weapon.spear",
        "Staves" => "weapon.staff",
        "Talismans" => "weapon.talisman",
        "Two Hand Axes" => "weapon.twoaxe",
        "Two Hand Maces" => "weapon.twomace",
        "Two Hand Swords" => "weapon.twosword",
        "Wands" => "weapon.wand",
        _ => return None,
    })
}

/// "+52 to maximum Life" -> ("# to maximum Life", [Some(52)]). A "#" already in the text is `None`.
fn normalize(text: &str) -> (String, Vec<Option<f64>>) {
    let mut key = String::with_capacity(text.len());
    let mut numbers = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        let signed = next.is_some_and(|n| n.is_ascii_digit() || n == '#');
        let after_word = key.ends_with(|p: char| p.is_alphanumeric() || p == '#');
        if c == '#' {
            numbers.push(None);
            key.push('#');
        } else if c == '+' && signed {
            // Dropped: the site's texts have no plus sign.
        } else if c.is_ascii_digit() || (c == '-' && signed && !after_word && next != Some('#')) {
            let mut number = String::from(c);
            while let Some(&n) = chars.peek() {
                let mut rest = chars.clone();
                rest.next();
                let inside =
                    matches!(n, '.' | ',') && rest.next().is_some_and(|d| d.is_ascii_digit());
                if !n.is_ascii_digit() && !inside {
                    break;
                }
                if n != ',' {
                    number.push(n);
                }
                chars.next();
            }
            numbers.push(number.parse().ok());
            key.push('#');
        } else {
            key.push(if c == '\n' { ' ' } else { c });
        }
    }
    // Tablets: the site has "a Map \n# use remaining" for "a Map\n10 uses remaining".
    (key.replace("  ", " ").replace("uses remaining", "use remaining"), numbers)
}

/// A mod's wording without its numbers, the same for every roll.
pub fn wording(text: &str) -> String {
    normalize(text).0
}

/// Removes roll ranges and trailing notes. Returns the mod group if the line names it.
fn clean(line: &str) -> (String, Option<&'static str>) {
    let mut line = line.split(" — Unscalable").next().unwrap_or(line).trim();
    let mut group = None;
    for (marker, name) in [
        (" (implicit)", "implicit"),
        (" (enchant)", "enchant"),
        (" (rune)", "rune"),
        // An "explicit" search also finds these three.
        (" (fractured)", "explicit"),
        (" (crafted)", "explicit"),
        (" (desecrated)", "explicit"),
    ] {
        if let Some(rest) = line.strip_suffix(marker) {
            line = rest;
            group = Some(name);
        }
    }
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('(') {
        let Some(len) = rest[open..].find(')') else { break };
        let is_range = rest[open + 1..open + len]
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
        out.push_str(&rest[..if is_range { open } else { open + len + 1 }]);
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    (out, group)
}

fn leading_number(text: &str) -> Option<u32> {
    text.split_whitespace().next()?.parse().ok()
}

/// `None` when the text is not a copied item.
pub fn parse(text: &str, db: &Db) -> Option<Item> {
    let text = text
        .replace(['\r', '\u{200b}'], "")
        .replace("You cannot use this item. Its stats will be ignored\n--------\n", "");
    let mut item = Item::default();
    let mut class = "";
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());

    let mut names = Vec::new();
    for line in lines.by_ref().take_while(|l| *l != SEPARATOR) {
        if let Some(value) = line.strip_prefix("Item Class: ") {
            class = value;
        } else if let Some(value) = line.strip_prefix("Rarity: ") {
            item.rarity = value.to_owned();
        } else {
            names.push(line);
        }
    }
    if item.rarity.is_empty() {
        return None;
    }
    item.base = db.base_type(names.last()?);
    if names.len() > 1 {
        item.name = names[0].to_owned();
    }
    item.category = category(class);
    item.exact_base =
        item.category.is_none() || matches!(item.rarity.as_str(), "Normal" | "Unique");

    let mut properties = Vec::new();
    for line in lines.by_ref() {
        properties.extend(line.split_once(": "));
        if let Some(value) = line.strip_prefix("Item Level: ") {
            item.item_level = leading_number(value);
            break;
        }
        if let Some(value) = line.strip_prefix("Stack Size: ") {
            item.stack = value.split('/').next().and_then(|n| n.replace(',', "").parse().ok());
        }
        if item.rarity == "Gem" && item.gem_level.is_none() {
            item.gem_level = line.strip_prefix("Level: ").and_then(leading_number);
        }
    }

    let lines: Vec<&str> = lines.collect();
    let quality = properties.iter().find(|(name, _)| *name == "Quality");
    item.quality = quality
        .and_then(|(_, value)| value.trim_start_matches('+').split('%').next()?.parse().ok());
    item.corrupted = lines.iter().any(|line| matches!(*line, "Corrupted" | "Twice Corrupted"));
    if item.category.is_some() {
        let fixed = item.corrupted || lines.contains(&"Mirrored");
        item.totals = totals(&properties, fixed);
    } else if item.is_waystone() {
        item.totals = waystone_bonuses(&properties);
    }
    let mut header = Header::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line == SEPARATOR {
            header = Header::default();
        } else if let Some(text) = line.strip_prefix("{ ") {
            header = Header::read(text);
        } else if line.starts_with("Unidentified") {
            // Only the base is known, so only the base can be compared.
            item.exact_base = true;
        } else if !line.starts_with("Note: ") {
            i += read_mod(&lines[i..], &header, class, db, &mut item);
            continue;
        }
        i += 1;
    }
    Some(item)
}

/// What makes a waystone worth more than another of its tier.
fn waystone_bonuses(properties: &[(&str, &str)]) -> Vec<Total> {
    let names = [
        ("Item Rarity", "map_iir"),
        ("Pack Size", "map_packsize"),
        ("Monster Rarity", "map_rare_monsters"),
        ("Monster Effectiveness", "map_magic_monsters"),
        ("Waystone Drop Chance", "map_bonus"),
    ];
    let bonus = |(label, id)| {
        let (_, value) = properties.iter().find(|(name, _)| *name == label)?;
        let value = value.trim_start_matches('+').split('%').next()?.parse().ok()?;
        Some(Total { label, id, value, selected: false })
    };
    names.into_iter().filter_map(bonus).collect()
}

/// The trade site compares these as if the item had 20% quality, unless it can no longer change.
fn totals(properties: &[(&str, &str)], fixed: bool) -> Vec<Total> {
    let property =
        |name: &str| properties.iter().find(|(n, _)| *n == name).map(|(_, value)| *value);
    let number = |text: &str| -> Option<f64> {
        let number = text.split([' ', '%']).next()?.trim_start_matches('+').replace(',', "");
        number.parse().ok()
    };
    // "27-36 (fire), 5-82 (lightning)" adds up to its two averages.
    let damage = |name: &str| -> f64 {
        let ranges = property(name).into_iter().flat_map(|value| value.split(", "));
        ranges
            .filter_map(|range| {
                let (low, high) = range.split(' ').next()?.split_once('-')?;
                Some((number(low)? + number(high)?) / 2.0)
            })
            .sum()
    };
    let quality = property("Quality").and_then(number).unwrap_or(0.0);
    let raise = if fixed || quality >= 20.0 { 1.0 } else { 120.0 / (100.0 + quality) };

    let speed = property("Attacks per Second").and_then(number).unwrap_or(0.0);
    let physical = damage("Physical Damage") * raise * speed;
    let elemental = ["Elemental Damage", "Fire Damage", "Cold Damage", "Lightning Damage"];
    let elemental = elemental.into_iter().map(damage).sum::<f64>() * speed;
    let all = physical + elemental + damage("Chaos Damage") * speed;
    let defence = |name: &str| property(name).and_then(number).unwrap_or(0.0);
    let sockets = property("Sockets").map_or(0, |sockets| sockets.matches('S').count());
    let found = [
        ("Total DPS", "dps", all),
        // On its own, one kind of damage is the total already.
        ("Physical DPS", "pdps", if physical < all { physical } else { 0.0 }),
        ("Elemental DPS", "edps", if elemental < all { elemental } else { 0.0 }),
        ("Armour", "ar", defence("Armour") * raise),
        ("Evasion", "ev", defence("Evasion Rating") * raise),
        ("Energy Shield", "es", defence("Energy Shield") * raise),
        ("Block", "block", defence("Block chance")),
        ("Sockets", SOCKETS, sockets as f64),
    ];
    found
        .into_iter()
        .filter(|(.., value)| *value > 0.0)
        .map(|(label, id, value)| Total { label, id, value, selected: false })
        .collect()
}

/// What a line such as `{ Prefix Modifier "Merciless" (Tier: 1) }` says about the mods below it.
#[derive(Default)]
struct Header {
    group: Option<&'static str>,
    tier: Option<String>,
}

impl Header {
    fn read(text: &str) -> Self {
        let group = match text.split(' ').next() {
            Some("Implicit") => "implicit",
            Some("Corruption") => "enchant",
            _ => "explicit",
        };
        let affix = [("Prefix Modifier", 'P'), ("Suffix Modifier", 'S')]
            .into_iter()
            .find_map(|(name, letter)| text.contains(name).then_some(letter));
        let tier = text.split_once("(Tier: ").and_then(|(_, rest)| rest.split_once(')'));
        let tier = affix.zip(tier).map(|(affix, (tier, _))| format!("{affix}{tier}"));
        Self { group: Some(group), tier }
    }
}

/// Reads one mod from the start of `lines` and returns how many lines it took.
fn read_mod(lines: &[&str], header: &Header, class: &str, db: &Db, item: &mut Item) -> usize {
    let available =
        lines.iter().take(3).take_while(|l| **l != SEPARATOR && !l.starts_with("{ ")).count();
    for count in (1..=available).rev() {
        let cleaned: Vec<_> = lines[..count].iter().map(|l| clean(l)).collect();
        let group = cleaned.iter().find_map(|(_, g)| *g).or(header.group);
        let text = cleaned.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        let Some((ids, value)) = db.find(&text, group.unwrap_or("explicit"), class) else {
            continue;
        };
        // The site adds up equal stats on one item, so equal lines are one filter.
        if let Some(same) = item.mods.iter_mut().find(|m| m.ids == ids) {
            same.text = format!("{}\n{text}", same.text);
            same.value = same.value.zip(value).map(|(a, b)| a + b);
        } else {
            item.mods.push(Mod { text, ids, value, tier: header.tier.clone(), selected: false });
        }
        return count;
    }
    let (text, group) = clean(lines[0]);
    if group.or(header.group).is_some() || text.contains(|c: char| c.is_ascii_digit()) {
        item.mods.push(Mod {
            text,
            ids: Vec::new(),
            value: None,
            tier: header.tier.clone(),
            selected: false,
        });
    }
    1
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn db() -> Db {
        let stat = |id: &str, text: &str| json!({ "id": id, "text": text });
        let stats = json!({ "result": [{ "entries": [
            stat("explicit.life", "# to maximum Life"),
            stat("implicit.boss", "Empowers the Map Boss of a Map \n# use remaining"),
            stat("explicit.gold", "#% increased Gold found in Map (Gold Piles)"),
            stat("explicit.fire", "#% to Fire Resistance"),
            stat("explicit.logbooks", "#% increased Quantity of Expedition Logbooks dropped by Runic Monsters in Map"),
            stat("fractured.fire", "#% to Fire Resistance"),
            stat("implicit.fire", "#% to Fire Resistance"),
            stat("explicit.phys", "#% increased Physical Damage"),
            stat("rune.phys", "#% increased Physical Damage"),
            stat("enchant.phys", "#% increased Physical Damage"),
            stat("rune.life", "# to maximum Life"),
            stat("explicit.strength", "# to Strength"),
            stat("explicit.infusions", "# to maximum number of Elemental Infusions"),
            stat("explicit.adds", "Adds # to # Physical Damage"),
            stat("explicit.speed", "#% increased Attack Speed"),
            stat("explicit.speed_local", "#% increased Attack Speed (Local)"),
            stat("explicit.req", "#% increased Attribute Requirements"),
            stat("explicit.ignite", "Ignites spread to Enemies that\nstay within 1.5 metres for # seconds"),
            stat("explicit.spirit_a", "# to Spirit"),
            stat("explicit.spirit_b", "# to Spirit"),
        ]}]});
        let items = json!({ "result": [{ "entries": [
            { "type": "Maul" }, { "type": "Temple Maul" }, { "type": "Siege Crossbow" },
            { "type": "Ruby Ring" }, { "type": "Divine Orb" },
        ]}]});
        Db::new(&stats, &items)
    }

    /// The game writes an invisible character into some mods.
    #[test]
    fn reads_a_mod_with_an_invisible_character() {
        let text = "Item Class: Tablet\nRarity: Rare\nMythical Secrets\nExpedition Tablet\n--------\nItem Level: 70\n--------\n\
            { Suffix Modifier \"of Knowledge\" (Tier: 1) }\n\
            23(15-25)% increased Quantity of \u{200b}Expedition Logbooks dropped by Runic Monsters in Map";
        let item = parse(text, &db()).unwrap();
        assert_eq!(item.mods[0].ids, ["explicit.logbooks"]);
        assert!(!item.mods[0].text.contains('\u{200b}'));
    }

    #[test]
    fn reads_advanced_rare() {
        let text = "Item Class: Crossbows\r\nRarity: Rare\r\nDragon Core\r\nSiege Crossbow\r\n--------\r\n\
            Physical Damage: 414-1,043 (augmented)\r\n--------\r\nItem Level: 82\r\n--------\r\n\
            36% increased Physical Damage (rune)\r\n--------\r\n\
            { Prefix Modifier \"Merciless\" (Tier: 1) — Damage }\r\n173(170-179)% increased Physical Damage\r\n\
            { Prefix Modifier \"Dictator's\" (Tier: 1) — Damage }\r\n78(75-79)% increased Physical Damage\r\n\
            { Prefix Modifier \"Flaring\" (Tier: 1) }\r\nAdds 54(37-55) to 94(63-94) Physical Damage (desecrated)\r\n\
            { Suffix Modifier \"of Infamy\" }\r\n25(23-25)% increased Attack Speed (fractured)\r\n\
            20% reduced Attribute Requirements\r\nLoads 2 additional bolts\r\n\
            --------\r\nNote: ~b/o 10 divine";
        let item = parse(text, &db()).unwrap();
        assert_eq!((item.name.as_str(), item.base.as_str()), ("Dragon Core", "Siege Crossbow"));
        assert_eq!(item.item_level, Some(82));
        let tiers: Vec<_> = item.mods.iter().map(|m| m.tier.as_deref()).collect();
        assert_eq!(tiers, [None, Some("P1"), Some("P1"), None, None, None]);
        assert_eq!(item.category, Some("weapon.crossbow"));
        let mods: Vec<_> =
            item.mods.iter().map(|m| (m.ids.first().map_or("", String::as_str), m.value)).collect();
        assert_eq!(
            mods,
            [
                ("rune.phys", Some(36.0)),
                ("explicit.phys", Some(251.0)),
                ("explicit.adds", Some(74.0)),
                ("explicit.speed_local", Some(25.0)),
                ("explicit.req", Some(-20.0)),
                ("", None),
            ]
        );
    }

    #[test]
    fn reads_plain_magic_implicit_and_multiline() {
        let text = "Item Class: Rings\nRarity: Magic\nStalwart Ruby Ring of Fire\n--------\n\
            Item Level: 5\n--------\n+29% to Fire Resistance (implicit)\n--------\n\
            +12% to Fire Resistance\n10% increased Attack Speed\n+30 to Spirit\n\
            Ignites spread to Enemies that\nstay within 1.5 metres for 4 seconds";
        let item = parse(text, &db()).unwrap();
        assert_eq!(item.base, "Ruby Ring");
        let ids: Vec<_> = item.mods.iter().map(|m| (m.ids.join(","), m.value)).collect();
        assert_eq!(
            ids,
            [
                ("implicit.fire".to_owned(), Some(29.0)),
                ("explicit.fire".to_owned(), Some(12.0)),
                ("explicit.speed".to_owned(), Some(10.0)),
                ("explicit.spirit_a,explicit.spirit_b".to_owned(), Some(30.0)),
                ("explicit.ignite".to_owned(), Some(4.0)),
            ]
        );
    }

    #[test]
    fn reads_items_without_mods_and_rejects_other_text() {
        let gem = parse("Rarity: Gem\nMirage Archer\n--------\nMeta\nLevel: 14\n", &db()).unwrap();
        assert_eq!((gem.base.as_str(), gem.gem_level), ("Mirage Archer", Some(14)));
        let maul = "Item Class: Two Hand Maces\nRarity: Normal\nSuperior Temple Maul\n--------\n";
        assert_eq!(parse(maul, &db()).unwrap().base, "Temple Maul");
        let orbs = "Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 1,203/10\n";
        assert_eq!(parse(orbs, &db()).unwrap().stack, Some(1203));
        assert!(parse("just some chat text", &db()).is_none());
        assert!(parse("Rarity: Rare", &db()).is_none());
        assert!(parse("", &db()).is_none());
    }

    #[test]
    fn totals_match_the_trade_site() {
        let totals = |class: &str, properties: &str, end: &str| {
            let text = format!(
                "Item Class: {class}\nRarity: Rare\nX\nY\n--------\n{properties}\n--------\n\
                 Item Level: 80\n--------\n+5 to maximum Life\n{end}"
            );
            let item = parse(&text, &db()).unwrap();
            let round = |t: &Total| (t.id, (t.value * 100.0).round() / 100.0);
            item.totals.iter().map(round).collect::<Vec<_>>()
        };
        // Items listed on the trade site, with the totals it gave them.
        let bow = "Quality: +5% (augmented)\nPhysical Damage: 47-79 (augmented)\n\
            Elemental Damage: 31-56 (fire), 12-206 (lightning)\nChaos Damage: 28-64 (chaos)\nAttacks per Second: 1.20";
        assert_eq!(totals("Bows", bow, ""), [("dps", 324.6), ("pdps", 86.4), ("edps", 183.0)]);
        let chest = "Quality: +5% (augmented)\nArmour: 1,510 (augmented)\nEnergy Shield: 142";
        assert_eq!(totals("Body Armours", chest, ""), [("ar", 1725.71), ("es", 162.29)]);
        assert_eq!(totals("Body Armours", chest, "Corrupted"), [("ar", 1510.0), ("es", 142.0)]);
        let crossbow = "Quality: +29%\nPhysical Damage: 414-1,043\nAttacks per Second: 2.00";
        assert_eq!(totals("Crossbows", crossbow, ""), [("dps", 1457.0)]);
        assert_eq!(totals("Rings", "Quality: +5%", ""), []);
        assert_eq!(totals("Body Armours", chest, "Twice Corrupted")[0], ("ar", 1510.0));
        assert_eq!(totals("Gloves", "Sockets: S S ", ""), [("rune_sockets", 2.0)]);
    }

    #[test]
    fn reads_what_a_waystone_gives() {
        let text = "Item Class: Waystones\nRarity: Rare\nTranquil Path\nWaystone (Tier 16)\n--------\n\
            Monster Level: 80\nRevives Available: 0 (augmented)\nItem Rarity: +12% (augmented)\n\
            Pack Size: +24% (augmented)\nWaystone Drop Chance: +90% (augmented)\n--------\nItem Level: 80\n";
        let item = parse(text, &db()).unwrap();
        let bonuses: Vec<_> = item.totals.iter().map(|t| (t.id, t.value)).collect();
        assert_eq!(bonuses, [("map_iir", 12.0), ("map_packsize", 24.0), ("map_bonus", 90.0)]);
    }

    #[test]
    fn numbers() {
        assert_eq!(
            normalize("-5.5% x 1,043-7 a-b"),
            ("#% x #-# a-b".into(), vec![Some(-5.5), Some(1043.0), Some(7.0)])
        );
        assert_eq!(clean("Legacy of Gold(...) — Unscalable Value").0, "Legacy of Gold");
    }
}
