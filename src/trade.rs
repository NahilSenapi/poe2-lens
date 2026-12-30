//! The trade site's API: building searches, running them, and staying inside its limits.
use crate::{
    castles::{self, Castle},
    item::{Db, Item},
    scan::Icon,
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const API: &str = "https://www.pathofexile.com/api/trade2";
const SITE: &str = "https://www.pathofexile.com/trade2/search/poe2";
const IMAGES: &str = "https://web.poecdn.com";
const CASTLES: &str = "https://web.poecdn.com/api/endgame-castles";
const WIKI: &str = "https://www.poe2wiki.net/wiki/Special:Search";
const RELEASES: &str = "https://api.github.com/repos/NahilSenapi/poe2-lens/releases/latest";
const NINJA: &str = "https://poe.ninja/poe2/api/economy/exchange/current/overview";
const PICTURES: &str = "https://assets.poe.ninja/";
/// poe.ninja refreshes PoE 2 prices about once an hour.
pub const PRICE_LIFETIME: Duration = Duration::from_secs(60 * 60);
const DATA_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
/// As poe.ninja calls them, and as shown.
pub const EXCHANGE_CATEGORIES: [(&str, &str); 15] = [
    ("Currency", "Currency"),
    ("Fragments", "Fragments"),
    ("Abyss", "Abyss"),
    ("UncutGems", "Uncut gems"),
    ("LineageSupportGems", "Lineage supports"),
    ("Essences", "Essences"),
    ("SoulCores", "Soul cores"),
    ("Idols", "Idols"),
    ("Runes", "Runes"),
    ("Ritual", "Ritual"),
    ("Expedition", "Expedition"),
    ("Delirium", "Delirium"),
    ("Breach", "Breach"),
    ("Verisium", "Verisium"),
    ("Forgemarks", "Forgemarks"),
];
/// Item pictures downloaded at the same time.
const DOWNLOADS: usize = 4;
/// How many each of them may miss. Their items are not recognised until the app starts again.
const SPARE: usize = 3;
/// The site locks out for up to 30 minutes. A nonsense answer must not block, or overflow the clock.
const MAX_WAIT: u64 = 60 * 60;
/// The same search within this time gets the same answer, because the site counts every search.
const SEARCH_LIFETIME: Duration = Duration::from_secs(5 * 60);
const WAITS_FILE: &str = "trade-waits.json";
/// Most listings one fetch may ask for.
const PAGE: usize = 10;
const MAX_PAGES: usize = 3;
/// Highest query cost accepted without a login. Costs below were measured, they are not documented.
pub const MAX_COST: usize = 50;

#[derive(Clone)]
pub struct Listing {
    pub price: String,
    pub item_level: u64,
    pub listed: String,
}

#[derive(Clone)]
pub struct Results {
    pub total: u64,
    pub listings: Vec<Listing>,
}

/// What the in-game currency exchange pays for one item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExchangePrice {
    pub divine: f64,
    pub exalted: f64,
}

impl std::ops::Mul<f64> for ExchangePrice {
    type Output = Self;

    fn mul(self, count: f64) -> Self {
        Self { divine: self.divine * count, exalted: self.exalted * count }
    }
}

impl std::iter::Sum for ExchangePrice {
    fn sum<I: Iterator<Item = Self>>(prices: I) -> Self {
        prices.fold(Self::default(), |a, b| Self {
            divine: a.divine + b.divine,
            exalted: a.exalted + b.exalted,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quote {
    pub price: ExchangePrice,
    /// Change against the divine orb since 7 days ago, in percent, after each of those days.
    pub history: Option<[f64; 7]>,
    /// How much of it changes hands, in divine orbs. poe.ninja does not say over what time.
    pub traded: f64,
    /// Its shown name, from `EXCHANGE_CATEGORIES`.
    pub category: &'static str,
}

impl Quote {
    /// The change over all 7 days.
    pub fn trend(&self) -> Option<f64> {
        self.history.map(|days| days[6])
    }
}

pub enum Answer {
    Listings(Results),
    Exchange(Quote),
}

#[derive(Clone)]
pub struct Prices {
    league: String,
    pub loaded: Instant,
    pub by_name: HashMap<String, Quote>,
    /// Addresses of the items' pictures, by name.
    pub pictures: HashMap<String, String>,
}

pub struct Client {
    agent: ureq::Agent,
    prices: Option<Prices>,
    icons: Vec<Icon>,
    waits: Waits,
    recent: HashMap<String, (Instant, Results)>,
}

/// Seconds since 1970 before which a request gets the user's IP locked out, for up to 30 minutes.
/// The site counts the two kinds apart. Kept in a file, or a restart would forget them.
#[derive(Default, Serialize, Deserialize)]
struct Waits {
    search: u64,
    fetch: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Search,
    Fetch,
    /// Item and league names, loaded once a day.
    Data,
}

impl Waits {
    /// `everything` is for a lockout that names no kind, which covers the whole site.
    fn block(&mut self, kind: Kind, everything: bool, until: u64) {
        if everything || kind == Kind::Search {
            self.search = self.search.max(until);
        }
        if everything || kind == Kind::Fetch {
            self.fetch = self.fetch.max(until);
        }
    }

    fn check(&self, kind: Kind, now: u64) -> Result<()> {
        let until = match kind {
            Kind::Search => self.search,
            Kind::Fetch => self.fetch,
            Kind::Data => 0,
        };
        let left = until.saturating_sub(now);
        // More can only come from a changed clock.
        if left == 0 || left > MAX_WAIT {
            return Ok(());
        }
        let left =
            if left < 100 { format!("{left} s") } else { format!("{} min", left.div_ceil(60)) };
        bail!(
            "The trade site allows no more searches for now. Try again in {left}. Searches on its website and in other price checkers count too."
        )
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

pub fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .user_agent(concat!(
            "poe2-lens/",
            env!("CARGO_PKG_VERSION"),
            " (+",
            env!("CARGO_PKG_REPOSITORY"),
            ")"
        ))
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        // Also refuses a redirect to an unprotected address.
        .https_only(true)
        .build();
    config.into()
}

impl Client {
    pub fn new() -> Self {
        Self {
            agent: agent(),
            prices: None,
            icons: Vec::new(),
            waits: crate::load_json(WAITS_FILE),
            recent: HashMap::new(),
        }
    }

    /// Loads the league names and everything the item parser needs.
    pub fn load(&mut self) -> Result<(Vec<String>, Db)> {
        let mut get = |what: &str| self.data(what);
        let leagues: Vec<String> = get("leagues")?["result"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|league| league["realm"] == "poe2")
            .filter_map(|league| league["id"].as_str().map(str::to_owned))
            .collect();
        if leagues.is_empty() {
            bail!("The trade site listed no leagues");
        }
        Ok((leagues, Db::new(&get("stats")?, &get("items")?)))
    }

    /// The site counts these downloads too, so keep them for a day.
    fn data(&mut self, what: &str) -> Result<Value> {
        let file = crate::data_dir().map(|dir| dir.join(format!("{what}.json")));
        let saved = || serde_json::from_slice(&std::fs::read(file.as_ref()?).ok()?).ok();
        let fresh = file
            .as_ref()
            .and_then(|f| f.metadata().ok()?.modified().ok()?.elapsed().ok())
            .is_some_and(|age| age < DATA_LIFETIME);
        if let Some(data) = saved().filter(|_| fresh) {
            return Ok(data);
        }
        let response = self.agent.get(format!("{API}/data/{what}")).call();
        match self.read(Kind::Data, response) {
            Ok(data) => {
                if let Some(file) = &file {
                    // Failing to save only means downloading again next time.
                    let _ = std::fs::write(file, data.to_string());
                }
                Ok(data)
            }
            // Old data still knows nearly every item.
            Err(error) => {
                crate::log!(
                    "trade data \"{what}\" failed, using the old file if there is one: {error:#}"
                );
                saved().ok_or(error)
            }
        }
    }

    pub fn search(&mut self, league: &str, query: &Value, unique: bool) -> Result<Results> {
        let key = format!("{league} {query}");
        self.recent.retain(|_, (made, _)| made.elapsed() < SEARCH_LIFETIME);
        if let Some((_, results)) = self.recent.get(&key) {
            crate::log!("same search as before, so the same answer");
            return Ok(results.clone());
        }
        self.waits.check(Kind::Search, now())?;
        let url = format!("{API}/search/poe2/{}", encode(league));
        let response = self.agent.post(url).send_json(query);
        let found = self.read(Kind::Search, response)?;
        let total = found["total"].as_u64().unwrap_or(0);
        let ids: Vec<&str> =
            found["result"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let id = found["id"].as_str().context("The trade site sent no search id")?;
        let mut shown = Vec::new();
        // Later pages matter only when uniques crowd out the first one.
        for page in ids.chunks(PAGE).take(MAX_PAGES) {
            self.waits.check(Kind::Fetch, now())?;
            let url = format!("{API}/fetch/{}?query={id}&realm=poe2", page.join(","));
            let response = self.agent.get(url).call();
            shown.append(&mut listings(&self.read(Kind::Fetch, response)?, unique));
            if shown.len() >= PAGE / 2 {
                break;
            }
        }
        let results = Results { total, listings: shown };
        self.recent.insert(key, (Instant::now(), results.clone()));
        Ok(results)
    }

    /// Currency exchange prices by item name.
    pub fn exchange_prices(&mut self, league: &str) -> Result<&HashMap<String, Quote>> {
        let fresh = self
            .prices
            .as_ref()
            .is_some_and(|p| p.league == league && p.loaded.elapsed() < PRICE_LIFETIME);
        if !fresh {
            let mut by_name = HashMap::new();
            let mut pictures = HashMap::new();
            let mut growth = HashMap::from([("divine".to_owned(), [1.0; 7])]);
            for (category, label) in EXCHANGE_CATEGORIES {
                let url = format!("{NINJA}?league={}&type={category}", encode(league));
                let mut response =
                    self.agent.get(url).call().context("Cannot reach poe.ninja for prices")?;
                if response.status() != 200 {
                    bail!("poe.ninja error {}", response.status().as_u16());
                }
                let overview = response.body_mut().read_json()?;
                read_prices(&overview, label, &mut by_name, &mut growth);
                read_pictures(&overview, &mut pictures);
            }
            crate::log!("poe.ninja: {} prices for {league}", by_name.len());
            self.prices = Some(Prices {
                league: league.to_owned(),
                loaded: Instant::now(),
                by_name,
                pictures,
            });
        }
        Ok(&self.prices.as_ref().expect("loaded above").by_name)
    }

    /// A copy of all exchange prices.
    pub fn market(&mut self, league: &str) -> Result<Prices> {
        self.exchange_prices(league)?;
        Ok(self.prices.clone().expect("loaded above"))
    }

    /// The version of the newest release. `None` if GitHub shows none, as for a private project.
    pub fn newest_version(&self) -> Result<Option<String>> {
        let mut response = self.agent.get(RELEASES).call().context("Cannot reach GitHub")?;
        match response.status().as_u16() {
            200 => {
                let release: Value = response.body_mut().read_json()?;
                let version = release["tag_name"].as_str().context("Unreadable answer")?;
                Ok(Some(version.trim_start_matches('v').to_owned()))
            }
            404 => Ok(None),
            status => bail!("GitHub error {status}"),
        }
    }

    /// `None` if the league has no castles.
    pub fn castles(&self, league: &str) -> Result<Option<Vec<Castle>>> {
        let url = format!("{CASTLES}/{}", encode(league));
        let mut response =
            self.agent.get(url).call().context("Cannot reach the game's website for castles")?;
        match response.status().as_u16() {
            200 => {
                let answer = response.body_mut().read_json()?;
                castles::parse(&answer).context("Unreadable castle data").map(Some)
            }
            404 => Ok(None),
            status => bail!("Castle data error {status}"),
        }
    }

    /// Pictures of everything that stacks, except gems, which look alike at every level.
    /// Downloaded once, the first time a stash tab or ritual window is read.
    pub fn icons(&mut self) -> Result<&[Icon]> {
        if self.icons.is_empty() {
            let dir = crate::data_dir().context("Windows gave no folder for app data")?;
            let dir = dir.join("icons");
            std::fs::create_dir_all(&dir)?;
            let items = self.data("static")?;
            let mut names: BTreeMap<&str, Vec<String>> = BTreeMap::new();
            for group in items["result"].as_array().into_iter().flatten() {
                if group["id"] == "UncutGems" {
                    continue;
                }
                for item in group["entries"].as_array().into_iter().flatten() {
                    if let (Some(name), Some(image)) =
                        (item["text"].as_str(), item["image"].as_str())
                    {
                        names.entry(image).or_default().push(name.to_owned());
                    }
                }
            }
            if names.is_empty() {
                bail!("The trade site listed no items");
            }
            let names: Vec<_> = names.into_iter().collect();
            let (client, dir) = (&*self, &dir);
            // One after the other would take most of a minute the first time.
            let parts: Vec<Result<Vec<Icon>>> = std::thread::scope(|scope| {
                let threads: Vec<_> = names
                    .chunks(names.len().div_ceil(DOWNLOADS))
                    .map(|part| {
                        let load = |(image, names): &(&str, Vec<String>)| {
                            client.icon(dir, image, names.clone())
                        };
                        scope.spawn(move || nearly_all(part.iter().map(load)))
                    })
                    .collect();
                threads.into_iter().map(|t| t.join().expect("no panics in icon")).collect()
            });
            crate::log!("item pictures: {} addresses", names.len());
            self.icons = parts.into_iter().collect::<Result<Vec<_>>>()?.concat();
        }
        Ok(&self.icons)
    }

    fn icon(&self, dir: &Path, image: &str, names: Vec<String>) -> Result<Icon> {
        let file = dir.join(icon_file(image));
        let saved =
            std::fs::read(&file).ok().and_then(|bytes| image::load_from_memory(&bytes).ok());
        let picture = match saved {
            Some(picture) => picture,
            None => {
                let mut response = self
                    .agent
                    .get(format!("{IMAGES}{image}"))
                    .call()
                    .context("Cannot download item pictures")?;
                if response.status() != 200 {
                    bail!("Item picture error {}", response.status().as_u16());
                }
                let bytes = response.body_mut().read_to_vec()?;
                let picture = image::load_from_memory(&bytes).context("Unreadable item picture")?;
                // Failing to save only means downloading again next time.
                let _ = std::fs::write(&file, bytes);
                picture
            }
        };
        let picture = picture.into_rgba8();
        let (width, height) = picture.dimensions();
        let pixels = picture.as_raw().as_chunks().0;
        Ok(Icon::new(names, pixels, width as usize, height as usize))
    }

    fn read(
        &mut self,
        kind: Kind,
        response: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Value> {
        let mut response = response.context("Cannot reach the trade site")?;
        let header = |name: &str| {
            response.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default()
        };
        let mut wait = limit_wait(header("x-rate-limit-ip"), header("x-rate-limit-ip-state"));
        let status = response.status().as_u16();
        crate::log!(
            "trade site: {status}, {}, limit \"{}\", used \"{}\", retry after \"{}\"",
            header("x-rate-limit-policy"),
            header("x-rate-limit-ip"),
            header("x-rate-limit-ip-state"),
            header("retry-after")
        );
        if status == 429 {
            wait = wait.max(header("retry-after").parse().unwrap_or(60));
        }
        if wait > 0 {
            let everything = status == 429 && header("x-rate-limit-policy").is_empty();
            self.waits.block(kind, everything, now() + wait.min(MAX_WAIT));
            if let Err(error) = crate::save_json(WAITS_FILE, &self.waits) {
                crate::log!("cannot save the trade site's wait: {error:#}");
            }
        }
        if status == 429 {
            self.waits.check(kind, now())?;
        }
        let body: Result<Value, _> = response.body_mut().read_json();
        if status != 200 {
            let message = body.ok().and_then(|b| b["error"]["message"].as_str().map(str::to_owned));
            bail!("Trade site error {status}: {}", message.unwrap_or_else(|| "no details".into()));
        }
        body.context("The trade site sent an unreadable answer")
    }
}

/// The part of the address that is unique to the picture, safe to use as a file name.
pub fn icon_file(image: &str) -> String {
    let mut parts = image.rsplit('/');
    let (name, hash) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    format!("{hash}-{name}")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '-' })
        .collect()
}

/// By what factor a price changed since 7 days ago, after each of those days.
fn factors(line: &Value) -> Option<[f64; 7]> {
    let mut last = 0.0;
    let days = line["sparkline"]["data"].as_array()?.iter().map(|day| {
        // Without a sale the price stays as it was.
        last = day.as_f64().unwrap_or(last);
        1.0 + last / 100.0
    });
    days.collect::<Vec<_>>().try_into().ok()
}

/// `growth` collects by what factor each currency's own price in divine orbs changed over 7 days.
/// The currencies other items are traded for are in the first category.
fn read_prices(
    overview: &Value,
    category: &'static str,
    by_name: &mut HashMap<String, Quote>,
    growth: &mut HashMap<String, [f64; 7]>,
) {
    let core = &overview["core"];
    // Every value is in the primary currency; rates convert that into the others.
    let rate = |currency: &str| {
        if core["primary"] == currency { Some(1.0) } else { core["rates"][currency].as_f64() }
    };
    let (Some(divine), Some(exalted)) = (rate("divine"), rate("exalted")) else { return };
    let array = |key: &str| overview[key].as_array().into_iter().flatten();
    let names: HashMap<&str, &str> = array("items")
        .filter_map(|item| Some((item["id"].as_str()?, item["name"].as_str()?)))
        .collect();
    for line in array("lines").filter(|line| line["maxVolumeCurrency"] == "divine") {
        if let (Some(id @ ("chaos" | "exalted")), Some(factors)) =
            (line["id"].as_str(), factors(line))
        {
            growth.insert(id.to_owned(), factors);
        }
    }
    by_name.extend(array("lines").filter_map(|line| {
        let name = names.get(line["id"].as_str()?)?;
        let value = line["primaryValue"].as_f64()?;
        let price = ExchangePrice { divine: value * divine, exalted: value * exalted };
        // Each change is against the currency the item trades for most, which moves as well.
        let growth = line["maxVolumeCurrency"].as_str().and_then(|currency| growth.get(currency));
        let history = factors(line)
            .zip(growth)
            .filter(|_| line["id"] != "divine")
            .map(|(own, other)| std::array::from_fn(|day| (own[day] * other[day] - 1.0) * 100.0));
        let traded = line["volumePrimaryValue"].as_f64().unwrap_or(0.0) * divine;
        Some(((*name).to_owned(), Quote { price, history, traded, category }))
    }));
}

fn read_pictures(overview: &Value, by_name: &mut HashMap<String, String>) {
    let items = overview["items"].as_array().into_iter().flatten();
    by_name.extend(items.filter_map(|item| {
        // Never an address of someone else, whatever the answer says.
        let address = item["image"].as_str().filter(|address| address.starts_with(PICTURES))?;
        Some((item["name"].as_str()?.to_owned(), address.to_owned()))
    }));
}

/// Leaves out what failed, up to `SPARE` of them.
fn nearly_all<T>(results: impl Iterator<Item = Result<T>>) -> Result<Vec<T>> {
    let mut missing = 0;
    let mut found = Vec::new();
    for result in results {
        match result {
            Ok(one) => found.push(one),
            Err(error) if missing < SPARE => {
                missing += 1;
                crate::log!("left out: {error:#}");
            }
            Err(error) => return Err(error),
        }
    }
    Ok(found)
}

/// Seconds to wait after a response. Rules look like "5:10:60" (hits:period:penalty),
/// and the state repeats that shape with the current hits and any active penalty.
// shortcut: waits a whole period once a rule is full; track each hit's time if that feels too long.
fn limit_wait(rules: &str, state: &str) -> u64 {
    let parse = |s: &str| -> Vec<u64> { s.split(':').filter_map(|n| n.parse().ok()).collect() };
    rules
        .split(',')
        .zip(state.split(','))
        .map(|(rule, state)| match (&parse(rule)[..], &parse(state)[..]) {
            (&[max, period, _], &[hits, _, penalty]) => {
                penalty.max(if hits >= max { period } else { 0 })
            }
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

fn listings(fetched: &Value, unique: bool) -> Vec<Listing> {
    fetched["result"]
        .as_array()
        .into_iter()
        .flatten()
        // Uniques share base types with rares. Asking the site to exclude them would cost a mod filter.
        .filter(|entry| unique || entry["item"]["rarity"] != "Unique")
        .filter_map(|entry| {
            let price = &entry["listing"]["price"];
            Some(Listing {
                price: format!("{} {}", price["amount"].as_f64()?, price["currency"].as_str()?),
                item_level: entry["item"]["ilvl"].as_u64().unwrap_or(0),
                listed: entry["listing"]["indexed"].as_str()?.get(..10)?.to_owned(),
            })
        })
        .collect()
}

/// `tolerance` is the share of each roll a listing must reach, e.g. 0.9.
pub fn query(item: &Item, tolerance: f64) -> Value {
    let mut query = json!({
        // Currency is not sold through instant buyout.
        "status": { "option": if item.rarity == "Currency" { "available" } else { "securable" } },
    });
    if item.rarity == "Unique" && !item.name.is_empty() {
        query["name"] = json!(item.name);
    }
    match item.category {
        Some(category) if !item.exact_base => {
            query["filters"]["type_filters"]["filters"]["category"] = json!({ "option": category });
        }
        _ => query["type"] = json!(item.base),
    }
    if let Some(rarity) = rarity_filter(item) {
        query["filters"]["type_filters"]["filters"]["rarity"] = json!({ "option": rarity });
    }
    if let Some(level) = item_level_filter(item) {
        query["filters"]["type_filters"]["filters"]["ilvl"] = json!({ "min": level });
    }
    if let Some(level) = item.gem_level {
        query["filters"]["misc_filters"]["filters"]["gem_level"] = json!({ "min": level });
    }

    let limit = |value: f64| (value * tolerance * 100.0).round() / 100.0;
    for total in item.totals.iter().filter(|t| t.selected) {
        query["filters"]["equipment_filters"]["filters"][total.id] =
            json!({ "min": limit(total.value) });
    }

    let mut all = Vec::new();
    let mut groups = Vec::new();
    for m in item.mods.iter().filter(|m| m.selected) {
        let value = match m.value.map(limit) {
            Some(limit) if limit < 0.0 => json!({ "max": limit }),
            Some(limit) => json!({ "min": limit }),
            None => json!({}),
        };
        let mut filters: Vec<Value> =
            m.ids.iter().map(|id| json!({ "id": id, "value": value })).collect();
        if filters.len() == 1 {
            all.append(&mut filters);
        } else {
            // Several stats read the same in game; any of them will do.
            groups.push(json!({ "type": "count", "value": { "min": 1 }, "filters": filters }));
        }
    }
    if !all.is_empty() {
        groups.push(json!({ "type": "and", "filters": all }));
    }
    query["stats"] = json!(groups);
    json!({ "query": query, "sort": { "price": "asc" } })
}

/// Left out for magic and rare items, where it would cost a mod filter.
fn rarity_filter(item: &Item) -> Option<&'static str> {
    match item.rarity.as_str() {
        "Normal" => Some("normal"),
        "Unique" if item.name.is_empty() => Some("unique"),
        _ => None,
    }
}

/// A plain base is worth its item level; on anything else the mods matter more.
fn item_level_filter(item: &Item) -> Option<u32> {
    item.item_level.filter(|_| item.rarity == "Normal")
}

pub fn cost(item: &Item) -> usize {
    let mut cost = if item.exact_base { 15 } else { 25 };
    if item.rarity == "Unique" {
        cost += 5;
    }
    let type_filters =
        usize::from(rarity_filter(item).is_some()) + usize::from(item_level_filter(item).is_some());
    let totals = item.totals.iter().filter(|t| t.selected).count();
    if totals > 0 {
        let first = item.exact_base && type_filters == 0;
        cost += 5 * totals + if first { 10 } else { 5 };
    }
    if type_filters > 0 {
        cost += 5 * type_filters + if item.exact_base { 10 } else { 0 };
    }
    if item.gem_level.is_some() {
        cost += 15;
    }
    let selected = || item.mods.iter().filter(|m| m.selected);
    if selected().any(|m| m.ids.len() == 1) {
        cost += 10;
    }
    cost + selected()
        .map(|m| if m.ids.len() == 1 { 5 } else { 15 + 5 * m.ids.len() })
        .sum::<usize>()
}

/// Selects the mods that usually decide the price, as many as fit in a search without login.
pub fn select_defaults(item: &mut Item) {
    // Waystones are priced by tier; their mods are drawbacks.
    if item.rarity == "Unique" || item.base.starts_with("Waystone") {
        return;
    }
    const VALUABLE: [&str; 8] = [
        "Level of all",
        "Movement Speed",
        "maximum Life",
        "Physical Damage",
        "to Spirit",
        "Resistance",
        "Energy Shield",
        "Critical",
    ];
    let rank =
        |text: &str| VALUABLE.iter().position(|v| text.contains(v)).unwrap_or(VALUABLE.len());
    let mut order: Vec<usize> = (0..item.mods.len())
        .filter(|&i| item.mods[i].ids.first().is_some_and(|id| id.starts_with("explicit.")))
        .collect();
    order.sort_by_key(|&i| rank(&item.mods[i].text));
    if let Some(dps) = item.totals.iter_mut().find(|t| t.id == "dps") {
        dps.selected = true;
        // Already part of the damage per second.
        let counted = |text: &str| {
            text.contains("Attack Speed") || (text.contains("Damage") && !text.contains("Critical"))
        };
        order.retain(|&i| !counted(&item.mods[i].text));
    }
    for i in order {
        item.mods[i].selected = true;
        if cost(item) > MAX_COST {
            item.mods[i].selected = false;
        }
    }
}

/// The same search on the website, where the user's own login lifts the cost limit.
pub fn site_url(league: &str, query: &Value) -> String {
    format!("{SITE}/{}?q={}", encode(league), encode(&query.to_string()))
}

/// Opens the page of that name, or a search if there is none. For the browser only: the wiki turns
/// programs away.
pub fn wiki_url(name: &str) -> String {
    format!("{WIKI}?search={}&go=Go", encode(name))
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{parse, tests::db};

    #[test]
    fn builds_query_within_budget() {
        let text = "Item Class: Rings\nRarity: Rare\nRune Loop\nRuby Ring\n--------\nItem Level: 79\n--------\n\
            10% increased Attack Speed\n20% reduced Attribute Requirements\n+12% to Fire Resistance\n+100 to maximum Life";
        let mut item = parse(text, &db()).unwrap();
        select_defaults(&mut item);
        assert_eq!(cost(&item), MAX_COST);
        let q = query(&item, 0.9);
        assert_eq!(
            q["query"]["filters"]["type_filters"]["filters"]["category"]["option"],
            "accessory.ring"
        );
        let filters = &q["query"]["stats"][0]["filters"];
        assert_eq!(filters.as_array().unwrap().len(), 3);
        assert_eq!(filters[2], json!({ "id": "explicit.life", "value": { "min": 90.0 } }));
        item.mods[1].selected = true;
        let q = query(&item, 0.9);
        assert_eq!(q["query"]["stats"][0]["filters"][1]["value"], json!({ "max": -18.0 }));
        assert!(cost(&item) > MAX_COST);
    }

    #[test]
    fn searches_weapons_by_damage() {
        let text = "Item Class: Bows\nRarity: Rare\nX\nTemple Maul\n--------\nPhysical Damage: 90-110\n\
            Attacks per Second: 1.50\n--------\nItem Level: 79\n--------\n\
            50% increased Physical Damage\n+12% to Fire Resistance";
        let mut item = parse(text, &db()).unwrap();
        select_defaults(&mut item);
        let q = query(&item, 0.5);
        assert_eq!(
            q["query"]["filters"]["equipment_filters"]["filters"],
            json!({ "dps": { "min": 90.0 } })
        );
        let filters = &q["query"]["stats"][0]["filters"];
        assert_eq!(filters, &json!([{ "id": "explicit.fire", "value": { "min": 6.0 } }]));
        assert_eq!(cost(&item), 50);
        // What the site charged: one total on an exact base plus one mod, then three totals.
        item.exact_base = true;
        assert_eq!(cost(&item), 45);
        item.mods.iter_mut().for_each(|m| m.selected = false);
        for id in ["pdps", "edps"] {
            item.totals.push(crate::item::Total { label: "", id, value: 1.0, selected: true });
        }
        assert_eq!(cost(&item), 40);
    }

    #[test]
    fn respects_rate_limits() {
        let rules = "5:10:60,15:60:300";
        assert_eq!(limit_wait(rules, "1:10:0,1:60:0"), 0);
        assert_eq!(limit_wait(rules, "5:10:0,5:60:0"), 10);
        assert_eq!(limit_wait(rules, "5:10:0,15:60:0"), 60);
        assert_eq!(limit_wait(rules, "6:10:60,6:60:0"), 60);
        assert_eq!(limit_wait("", ""), 0);
    }

    #[test]
    fn counts_searches_and_fetches_apart() {
        let mut waits = Waits::default();
        waits.block(Kind::Search, false, 1_443);
        assert!(waits.check(Kind::Fetch, 1_000).is_ok());
        let message = waits.check(Kind::Search, 1_000).unwrap_err().to_string();
        assert!(message.contains("in 8 min"), "{message}");
        assert!(waits.check(Kind::Search, 1_443).is_ok());
        waits.block(Kind::Fetch, true, 1_060);
        assert!(waits.check(Kind::Fetch, 1_000).unwrap_err().to_string().contains("in 60 s"));
        // A shorter wait does not end a longer one.
        assert!(waits.check(Kind::Search, 1_100).is_err());
    }

    #[test]
    fn reads_exchange_prices() {
        let overview = json!({
            "core": { "primary": "divine", "rates": { "exalted": 400.0, "chaos": 14.0 } },
            "items": [
                { "id": "omen", "name": "Omen of Chance" }, { "id": "odd", "name": "Odd" },
                { "id": "chaos", "name": "Chaos Orb" }, { "id": "divine", "name": "Divine Orb" },
            ],
            "lines": [
                { "id": "omen", "primaryValue": 0.5, "volumePrimaryValue": 120.5, "maxVolumeCurrency": "chaos", "sparkline": { "data": [0, 10, null, 0, 0, 0, -25] } },
                { "id": "chaos", "primaryValue": 0.1, "maxVolumeCurrency": "divine", "sparkline": { "data": [0, 50, 50, 100, 100, 100, 100] } },
                { "id": "divine", "primaryValue": 1, "maxVolumeCurrency": "chaos", "sparkline": { "data": [0, 0, 0, 0, 0, 0, -50] } },
                { "id": "unknown", "primaryValue": 1 },
            ],
        });
        let mut prices = HashMap::new();
        let mut growth = HashMap::from([("divine".to_owned(), [1.0; 7])]);
        read_prices(&overview, "Ritual", &mut prices, &mut growth);
        assert_eq!(prices.len(), 3);
        assert_eq!(
            (prices["Chaos Orb"].trend(), prices["Divine Orb"].trend()),
            (Some(100.0), None)
        );
        let price = ExchangePrice { divine: 0.5, exalted: 200.0 };
        let omen = prices["Omen of Chance"];
        assert_eq!((omen.price, omen.traded, omen.category), (price, 120.5, "Ritual"));
        // Times what the chaos orb did on the same day. A day without a value is like the one before.
        let wanted = [0.0, 65.0, 65.0, 100.0, 100.0, 100.0, 50.0];
        let close = |(a, b): (f64, f64)| (a - b).abs() < 1e-9;
        assert!(omen.history.unwrap().into_iter().zip(wanted).all(close), "{omen:?}");
        assert_eq!(prices["Chaos Orb"].traded, 0.0);
        // Everything is in the primary currency, which is not always the divine orb.
        let overview = json!({
            "core": { "primary": "exalted", "rates": { "divine": 0.0025 } },
            "items": [{ "id": "omen", "name": "Omen of Chance" }],
            "lines": [{ "id": "omen", "primaryValue": 200, "volumePrimaryValue": 40_000 }],
        });
        read_prices(&overview, "Ritual", &mut prices, &mut growth);
        let wanted = Quote { price, history: None, traded: 100.0, category: "Ritual" };
        assert_eq!(prices["Omen of Chance"], wanted);
    }

    #[test]
    fn does_without_a_few_pictures() {
        let load = |bad: usize| {
            let mut asked = 0;
            let pictures = (0..100).map(|i| {
                asked += 1;
                if i < bad { Err(anyhow::anyhow!("no picture {i}")) } else { Ok(i) }
            });
            (nearly_all(pictures).map(|found| found.len()).map_err(|e| e.to_string()), asked)
        };
        assert_eq!(load(0), (Ok(100), 100));
        assert_eq!(load(SPARE), (Ok(100 - SPARE), 100));
        // Without network each one takes a while to fail, so it gives up.
        assert_eq!(load(100), (Err(format!("no picture {SPARE}")), SPARE + 1));
    }

    #[test]
    fn names_icon_files_safely() {
        assert_eq!(icon_file("/gen/image/Wz/fdc8/FireRune.png"), "fdc8-FireRune.png");
        assert_eq!(icon_file(r"/a/..\..\x/C:\b"), "..-..-x-C--b");
        let mut pictures = HashMap::new();
        let item = |name: &str, image: &str| json!({ "name": name, "image": image });
        let good = "https://assets.poe.ninja/poe2/items/omen/light.webp";
        let items = [item("Omen", good), item("Odd", "https://example.com/a.webp")];
        read_pictures(&json!({ "items": items }), &mut pictures);
        assert_eq!(pictures, HashMap::from([("Omen".to_owned(), good.to_owned())]));
        assert_eq!(icon_file(good), "omen-light.webp");
    }

    #[test]
    fn encodes_urls() {
        assert!(wiki_url("Aldur's Legacy").ends_with("?search=Aldur%27s%20Legacy&go=Go"));
        assert_eq!(encode("HC League {\"a\"}"), "HC%20League%20%7B%22a%22%7D");
    }
}
