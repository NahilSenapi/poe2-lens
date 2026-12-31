#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod castles;
mod guide;
mod item;
#[macro_use]
mod log;
mod maps;
mod market;
mod overlay;
mod pictures;
mod playstation;
mod scan;
mod screen;
mod session;
mod settings;
mod stash;
mod theme;
mod trade;
mod tray;

use anyhow::Context;
use castles::Castle;
use eframe::egui::{self, Align, Color32, Frame, Layout, RichText, vec2};
use item::{Db, Item};
use maps::Maps;
use market::Market;
use overlay::Window;
use pictures::Pictures;
use screen::{Picture, Word};
use session::{Gain, Session, Summary};
use settings::{Controller, Hotkey, Pad, Settings, Side};
use stash::{Stack, Tracker};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use trade::{Answer, ExchangePrice, Quote};
use windows_sys::Win32::Foundation::RECT;

const NOT_AFFILIATED: &str =
    "This product isn't affiliated with or endorsed by Grinding Gear Games in any way.";
const SIZES: [(f32, &str); 4] = [(0.85, "85%"), (1.0, "100%"), (1.15, "115%"), (1.3, "130%")];
const OPACITIES: [u8; 6] = [100, 90, 80, 70, 60, 50];
/// The website itself refreshes the castles about this often.
const CASTLES_LIFETIME: Duration = Duration::from_secs(4 * 60);
/// Height of the dashboard's own title bar.
const BAR: f32 = 50.0;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const DOWNLOADS: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const HISTORY_FILE: &str = "sessions.json";
/// How close to this item's rolls a listing must be.
const ROLLS: [(f64, &str); 3] = [(1.0, "Same rolls"), (0.9, "Broad (-10%)"), (0.75, "Wide (-25%)")];

enum Event {
    Loaded(anyhow::Result<(Vec<String>, Db)>),
    Overlay(overlay::Event),
    /// What the player chose at the icon next to the clock.
    Tray(tray::Choice),
    /// Carries the number of the search it answers, so late answers can be dropped.
    Found(u64, anyhow::Result<Answer>),
    Read(Reading),
    /// Carries a search number as well. `None` if no ritual window is open.
    Ritual(u64, anyhow::Result<Option<Ritual>>),
    /// Carries a search number as well, and the name and stack size of the item under the mouse,
    /// which the game did not copy.
    Named(u64, String, Option<u32>),
    /// Gold and XP, read because the player opened the inventory.
    Tracked {
        taken: Instant,
        gold: Option<u64>,
        xp: Option<f64>,
    },
    /// Carries the league. `None` if it has no castles.
    Castles(String, anyhow::Result<Option<Vec<Castle>>>),
    /// Carries the league.
    Prices(String, anyhow::Result<trade::Prices>),
    /// The newest version, `None` if GitHub shows none.
    Update(anyhow::Result<Option<String>>),
}

/// What a ritual window offers.
#[derive(Debug, Default, PartialEq)]
struct Ritual {
    grid: scan::Grid,
    goods: Vec<Good>,
    /// How many squares hold something else.
    unknown: usize,
}

#[derive(Debug, PartialEq)]
struct Good {
    stack: Stack,
    /// What else it can be, as the picture is the same. All are worth less.
    others: Vec<Stack>,
    /// Better versions have the same picture and cost more.
    dearer: bool,
    /// The column and row of its first square, and how many it covers.
    at: (usize, usize),
    size: (usize, usize),
    /// Its text, if the player copied it and there can be only one.
    copied: Option<String>,
}

impl Ritual {
    /// Takes the place of what was at its square, or of the same item at another of its squares.
    fn add(&mut self, mut new: Good) {
        if let Some(known) = self.goods.iter().find(|good| good.covers(new.at)) {
            (new.at, new.size) = (known.at, known.size);
        }
        let before = self.goods.len();
        self.goods.retain(|good| {
            good.at != new.at && (new.copied.is_none() || good.copied != new.copied)
        });
        if self.goods.len() == before {
            self.unknown = self.unknown.saturating_sub(1);
        }
        self.goods.push(new);
    }
}

impl Good {
    /// What it is worth, and how sure that is.
    fn price(&self) -> String {
        if self.stack.price.is_none() {
            return "No price".to_owned();
        }
        let sure = match () {
            () if !self.others.is_empty() => "?",
            () if self.dearer => "+",
            () => "",
        };
        short_price(self.stack.value()).replace("Under ", "<") + sure
    }

    /// Fits the list, where most items are omens.
    fn short_name(&self) -> String {
        let name = &self.stack.name;
        let name = name.strip_prefix("Omen of ").unwrap_or(name);
        match self.stack.count {
            1 => name.to_owned(),
            count => format!("{count}x {name}"),
        }
    }

    fn covers(&self, (column, row): (usize, usize)) -> bool {
        (self.at.0..self.at.0 + self.size.0).contains(&column)
            && (self.at.1..self.at.1 + self.size.1).contains(&row)
    }

    /// Where its price goes, in pixels from the corner of the squares: its lower right.
    fn mark(&self, cell: f32) -> egui::Rect {
        let width = (0.16 + 0.1 * self.price().len() as f32).min(1.0) * cell;
        let last = (self.at.0 + self.size.0, self.at.1 + self.size.1);
        let corner = egui::pos2(last.0 as f32 * cell, last.1 as f32 * cell);
        egui::Rect::from_min_max(corner - vec2(width, 0.28 * cell), corner).round()
    }
}

/// What one picture of the game showed.
struct Reading {
    league: String,
    taken: Instant,
    gold: Option<u64>,
    xp: Option<f64>,
    /// The tab's name and contents.
    stash: Option<(&'static str, Vec<Stack>)>,
    error: Option<anyhow::Error>,
}

enum Request {
    Load,
    Search {
        number: u64,
        league: String,
        query: serde_json::Value,
        unique: bool,
        exchange: Option<String>,
    },
    Read {
        league: String,
        taken: Instant,
        picture: Picture,
    },
    Ritual {
        number: u64,
        league: String,
        picture: Picture,
        mouse: (f32, f32),
    },
    /// Only gold and XP.
    Track {
        taken: Instant,
        picture: Picture,
    },
    Castles(String),
    Prices(String),
    Update,
}

enum Search {
    Idle,
    Running,
    Done(anyhow::Result<Answer>),
}

enum Update {
    NotAsked,
    Asking,
    Done(anyhow::Result<Option<String>>),
}

/// More would only make the price window cover more of the game.
const LISTINGS: usize = 5;
/// Of the price window while it lists what a ritual window offers.
const LIST_WIDTH: f32 = 300.0;
const NOTHING_TO_PRICE: &str = "The mouse is not on an item, and no ritual window or expedition reward list is open. Items on the ground must be picked up first.";
const GUESSED: &str = "~ Several maps were run between two readings, so this is divided by time.";

/// The dashboard's pages, as listed in its menu.
const PAGES: [(Tab, &str); 10] = [
    (Tab::Home, "Home"),
    (Tab::Price, "Price check"),
    (Tab::Market, "Market"),
    (Tab::Stash, "Stash"),
    (Tab::Session, "Session"),
    (Tab::Maps, "Maps"),
    (Tab::Guide, "Leveling guide"),
    (Tab::League, "League"),
    (Tab::Settings, "Settings"),
    (Tab::About, "About"),
];

fn pages() -> impl Iterator<Item = (Tab, &'static str)> {
    PAGES.into_iter().filter(|(tab, _)| stash::ON || *tab != Tab::Stash)
}

/// Drops the last column, which is the profit, while the stash is off.
fn with_profit<T>(columns: &[T]) -> &[T] {
    &columns[..columns.len() - usize::from(!stash::ON)]
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Home,
    Price,
    Market,
    Stash,
    Session,
    Maps,
    Guide,
    League,
    Settings,
    About,
}

impl Tab {
    fn of(window: Window) -> Self {
        match window {
            Window::Price | Window::Labels => Self::Price,
            Window::Stash => Self::Stash,
            Window::Session | Window::Tracker => Self::Session,
            Window::Guide => Self::Guide,
            Window::League => Self::League,
        }
    }
}

struct App {
    events: Receiver<Event>,
    requests: Sender<Request>,
    hotkeys: overlay::Hotkeys,
    /// The dashboard's page.
    tab: Tab,
    session: Option<Session>,
    guide: guide::Guide,
    settings: Settings,
    autostart: bool,
    start_hidden: bool,
    /// Whether the windows over the game were found.
    attached: bool,
    quitting: bool,
    /// While a window is dragged: how far the mouse is from the window's corner.
    grip: Option<(i32, i32)>,
    controller: Option<Controller>,
    /// How far the controller scrolled each window since it was last drawn; the dashboard is last.
    scroll: [f32; Window::ALL.len() + 1],
    history: Vec<Summary>,
    maps: Maps,
    /// How many days the Maps page shows, `None` for all.
    maps_days: Option<i64>,
    tracker: Tracker,
    worth: stash::Worth,
    /// The tab the last reading replaced: its name and what it held.
    replaced: Option<(String, stash::Tab)>,
    /// The last ritual window read, shown until the next price check.
    ritual: Option<Ritual>,
    /// The square and text of the item in it that was checked last.
    hovered: Option<((usize, usize), String)>,
    /// The price window shows that item, or another one, rather than the ritual's list.
    details: bool,
    /// How reading the screen went, shown under the tabs.
    status: Option<String>,
    /// A picture is being read.
    reading: bool,
    db: Option<Db>,
    leagues: Vec<String>,
    league: String,
    load_error: Option<String>,
    copied: Option<String>,
    item: Option<Item>,
    notice: Option<String>,
    tolerance: f64,
    search: Search,
    /// How many listings the price window has room for.
    listings: usize,
    /// The height kept for the answer while waiting for it, so the window does not jump.
    answer_height: f32,
    /// The search is the app's own choice, not the user's.
    first_try: bool,
    /// Nobody sells the item with the same runes, so they were taken out of the search.
    left_out: bool,
    /// A new item was checked and the price window has not appeared yet.
    unseen: bool,
    /// The price window was drawn at its final size.
    ready: bool,
    search_number: u64,
    /// The league whose castles were last asked for, and when.
    castles_asked: Option<(String, Instant)>,
    /// The answer to that. `None` while waiting for it.
    castles: Option<anyhow::Result<Option<Vec<Castle>>>>,
    market: Market,
    pictures: Pictures,
    update: Update,
}

fn main() -> eframe::Result {
    if overlay::already_running() {
        return Ok(());
    }
    if let Some(dir) = log::dir() {
        log::start(&dir);
    }
    log!("--- PoE2 Lens {} started, {}", env!("CARGO_PKG_VERSION"), overlay::computer());
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(overlay::TITLE)
            .with_icon(icon.expect("bundled file is valid"))
            .with_inner_size([1000.0, 830.0])
            .with_min_inner_size([680.0, 560.0])
            .with_decorations(false),
        centered: true,
        ..Default::default()
    };
    let ended = eframe::run_native(
        overlay::TITLE,
        options,
        Box::new(|cc| Ok(Box::new(Shared(Arc::new(Mutex::new(App::new(cc)?)))))),
    );
    // Without this line, the app was stopped from outside or crashed.
    log!("--- ended: {ended:?}");
    ended
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> anyhow::Result<Self> {
        theme::apply(&cc.egui_ctx);
        let (event_tx, events) = channel();
        let (requests, request_rx) = channel();

        let (tx, ctx) = (event_tx.clone(), cc.egui_ctx.clone());
        thread::spawn(move || {
            let mut client = trade::Client::new();
            let mut waiting = VecDeque::new();
            while let Some(request) = next_request(&mut waiting, &request_rx) {
                let what = match &request {
                    Request::Load => "load trade data",
                    Request::Search { .. } => "price check",
                    Request::Read { .. } => "read picture",
                    Request::Ritual { .. } => "read ritual window",
                    Request::Track { .. } => "read inventory",
                    Request::Castles(_) => "load castles",
                    Request::Prices(_) => "load prices",
                    Request::Update => "look for an update",
                };
                let started = Instant::now();
                let event = match request {
                    Request::Load => Event::Loaded(client.load()),
                    Request::Search { number, league, query, unique, exchange } => {
                        Event::Found(number, answer(&mut client, &league, &query, unique, exchange))
                    }
                    Request::Read { league, taken, picture } => {
                        Event::Read(read_picture(&mut client, league, taken, &picture))
                    }
                    Request::Ritual { number, league, picture, mouse } => {
                        read_offers(&mut client, number, &league, &picture, mouse)
                            .unwrap_or_else(|error| Event::Ritual(number, Err(error)))
                    }
                    Request::Track { taken, picture } => {
                        let (gold, xp) = read_inventory(&picture);
                        Event::Tracked { taken, gold, xp }
                    }
                    Request::Castles(league) => {
                        let castles = client.castles(&league);
                        Event::Castles(league, castles)
                    }
                    Request::Prices(league) => {
                        let prices = client.market(&league);
                        Event::Prices(league, prices)
                    }
                    Request::Update => Event::Update(client.newest_version()),
                };
                log!("{what}: took {} ms", started.elapsed().as_millis());
                let _ = tx.send(event);
                ctx.request_repaint();
            }
        });
        let _ = requests.send(Request::Load);

        let (tx, ctx) = (event_tx.clone(), cc.egui_ctx.clone());
        tray::start(move |choice| {
            let _ = tx.send(Event::Tray(choice));
            ctx.request_repaint();
        });

        let ctx = cc.egui_ctx.clone();
        let settings = Settings::load();
        log_start(cc, &settings);
        let (autostart, current) = overlay::autostart();
        if autostart && !current {
            // This version was started by hand, so it is the one to start from now on.
            let _ = overlay::set_autostart(true);
        }
        let hotkeys = overlay::start(window_handle(cc)?, config(&settings), move |event| {
            let _ = event_tx.send(Event::Overlay(event));
            ctx.request_repaint();
        });

        Ok(Self {
            events,
            requests,
            hotkeys,
            tab: Tab::Home,
            session: None,
            guide: guide::Guide::load(),
            settings,
            autostart,
            start_hidden: std::env::args().any(|arg| arg == overlay::HIDDEN),
            attached: false,
            quitting: false,
            grip: None,
            controller: None,
            scroll: Default::default(),
            history: load_json(HISTORY_FILE),
            maps: Maps::load(),
            maps_days: Some(7),
            tracker: Tracker::load(),
            worth: stash::Worth::load(),
            replaced: None,
            ritual: None,
            hovered: None,
            details: false,
            status: None,
            reading: false,
            db: None,
            leagues: Vec::new(),
            league: String::new(),
            load_error: None,
            copied: None,
            item: None,
            notice: None,
            tolerance: 0.9,
            search: Search::Idle,
            listings: LISTINGS,
            answer_height: 0.0,
            first_try: false,
            left_out: false,
            unseen: false,
            ready: false,
            search_number: 0,
            castles_asked: None,
            castles: None,
            market: Market::default(),
            pictures: Pictures::new(cc.egui_ctx.clone()),
            update: Update::NotAsked,
        })
    }

    fn handle(&mut self, event: Event) {
        log_event(&event);
        match event {
            Event::Loaded(Ok((leagues, db))) => {
                let saved = league_file().and_then(|file| std::fs::read_to_string(file).ok());
                // A saved league disappears when it ends; the site lists the current one first.
                self.league = saved
                    .filter(|league| leagues.contains(league))
                    .unwrap_or_else(|| leagues[0].clone());
                self.leagues = leagues;
                self.db = Some(db);
                self.read_copied();
                // To compare listings in different currencies.
                let _ = self.requests.send(Request::Prices(self.league.clone()));
            }
            Event::Loaded(Err(error)) => self.load_error = Some(format!("{error:#}")),
            Event::Overlay(overlay::Event::Game(log)) => {
                if self.session.as_ref().is_none_or(|s| *s.log() != log) {
                    self.maps.settle();
                    self.session = Some(Session::new(log));
                }
                self.store_session();
            }
            Event::Tray(tray::Choice::Open) => self.hotkeys.show_dashboard(true),
            Event::Tray(tray::Choice::Quit) => self.quitting = true,
            Event::Overlay(overlay::Event::Closed) => {
                self.store_session();
                // Its clock would go on.
                self.session = None;
                self.tab = Tab::Home;
            }
            Event::Overlay(overlay::Event::Zone { dashboard }) => self.follow(dashboard),
            Event::Overlay(overlay::Event::Controller(controller)) => self.controller = controller,
            Event::Overlay(overlay::Event::Scroll { dashboard: true, by }) => {
                self.scroll[Window::ALL.len()] += by;
            }
            Event::Overlay(overlay::Event::Scroll { dashboard: false, by }) => {
                for window in Window::ALL.into_iter().filter(|w| self.hotkeys.is_open(*w)) {
                    self.scroll[window as usize] += by;
                }
            }
            Event::Overlay(overlay::Event::Page { next }) => {
                let at = pages().position(|(tab, _)| tab == self.tab).unwrap_or(0);
                let to = if next { at + 1 } else { at.saturating_sub(1) };
                self.tab = pages().nth(to).map_or(self.tab, |(tab, _)| tab);
            }
            Event::Overlay(overlay::Event::Idle) => {
                self.store_session();
                self.tab = Tab::Home;
            }
            Event::Overlay(overlay::Event::Copied(text)) => {
                self.tab = Tab::Price;
                self.unseen = true;
                self.hovered = None;
                self.details = true;
                if !self.hotkeys.is_open(Window::Labels) {
                    self.ritual = None;
                } else if let Some((x, y)) = self.hotkeys.on_labels() {
                    let at = |part: f32, count: usize| (part * count as f32) as usize;
                    let square = (at(x, scan::RITUAL_COLUMNS), at(y, scan::RITUAL_ROWS));
                    self.hovered = Some((square, text.clone()));
                    self.details = false;
                }
                self.status = None;
                self.copied = Some(text);
                self.read_copied();
            }
            Event::Overlay(overlay::Event::Nothing(picture, mouse)) => {
                if self.settings.second_screen {
                    self.tab = Tab::Price;
                }
                self.unseen = true;
                self.ritual = None;
                self.hovered = None;
                self.details = false;
                self.status = None;
                self.copied = None;
                self.item = None;
                self.search = Search::Idle;
                self.search_number += 1;
                self.notice = Some(match picture {
                    Err(error) => format!("{error:#}"),
                    Ok(_) if self.league.is_empty() => {
                        "Still loading the leagues. Try again in a moment.".to_owned()
                    }
                    // See `Pictured` below.
                    Ok(_) if self.reading => {
                        "Still reading the last picture. Try again in a moment.".to_owned()
                    }
                    Ok(picture) => {
                        self.reading = true;
                        let (number, league) = (self.search_number, self.league.clone());
                        let _ =
                            self.requests.send(Request::Ritual { number, league, picture, mouse });
                        "Reading the screen...".to_owned()
                    }
                });
            }
            Event::Ritual(number, found) => {
                self.reading = false;
                if number == self.search_number {
                    match ritual_or_notice(found) {
                        Ok(ritual) => {
                            self.ritual = Some(ritual);
                            self.tab = Tab::Price;
                            self.label();
                        }
                        Err(notice) => self.notice = Some(notice),
                    }
                }
            }
            Event::Named(number, name, count) => {
                self.reading = false;
                if number == self.search_number {
                    self.tab = Tab::Price;
                    self.details = true;
                    let stack = count.map(|count| format!("\n--------\nStack Size: {count}/"));
                    let stack = stack.unwrap_or_default();
                    self.copied = Some(format!("Rarity: Currency\n{name}{stack}"));
                    self.read_copied();
                }
            }
            Event::Found(number, result) if number == self.search_number => {
                let none = matches!(&result, Ok(Answer::Listings(found)) if found.total == 0);
                if none && self.first_try && self.item.as_mut().is_some_and(trade::leave_out_added)
                {
                    self.start_search();
                    self.left_out = true;
                    return;
                }
                self.search = Search::Done(result);
                self.price_hovered();
            }
            Event::Found(..) => {}
            Event::Overlay(overlay::Event::Pictured(Ok(_))) if self.league.is_empty() => {
                self.status = Some("Still loading the leagues. Try again in a moment.".to_owned());
                self.hotkeys.show(Window::Session, None);
            }
            // Each takes up to 33 MB, so they must not pile up while the network is slow.
            Event::Overlay(overlay::Event::Pictured(Ok(_))) if self.reading => {}
            Event::Overlay(overlay::Event::Pictured(Ok(picture))) => {
                self.reading = true;
                self.status = Some("Reading the screen...".to_owned());
                let league = self.league.clone();
                let _ =
                    self.requests.send(Request::Read { league, taken: Instant::now(), picture });
            }
            Event::Overlay(overlay::Event::Pictured(Err(error))) => {
                self.status = Some(format!("{error:#}"));
                self.hotkeys.show(Window::Session, None);
            }
            Event::Overlay(overlay::Event::Taken(hotkey)) => {
                self.status = Some(format!(
                    "Another app uses {}. Pick a different hotkey in Settings.",
                    hotkey.label()
                ));
            }
            // Already in the log. The player did not ask for this one, so it stays quiet.
            Event::Overlay(overlay::Event::Inventory(Err(_))) => {}
            Event::Overlay(overlay::Event::Inventory(Ok(_))) if self.reading => {}
            Event::Overlay(overlay::Event::Inventory(Ok(picture))) => {
                self.reading = true;
                let _ = self.requests.send(Request::Track { taken: Instant::now(), picture });
            }
            Event::Tracked { taken, gold, xp } => {
                self.reading = false;
                self.record(taken, gold, xp);
                self.store_session();
            }
            Event::Read(reading) => {
                self.reading = false;
                self.keep(reading);
            }
            Event::Update(newest) => self.update = Update::Done(newest),
            Event::Castles(league, castles) => {
                if self.castles_asked.as_ref().is_some_and(|(asked, _)| *asked == league) {
                    self.castles = Some(castles);
                }
            }
            Event::Prices(league, prices) if league == self.market.league => {
                self.market.asked = false;
                match prices {
                    Ok(prices) => {
                        self.market.loaded = Some(prices.loaded);
                        self.market.prices = prices.by_name;
                        self.market.pictures = prices.pictures;
                        self.pictures.retry();
                    }
                    Err(error) => self.market.error = Some(format!("{error:#}")),
                }
            }
            Event::Prices(..) => {}
        }
    }

    /// Puts the prices on the items in the ritual window.
    fn label(&self) {
        let Some(ritual) = &self.ritual else { return };
        let scan::Grid { left, top, cell } = ritual.grid;
        if cell == 0.0 {
            return;
        }
        let pixels = |area: egui::Rect| RECT {
            left: area.left().round() as i32,
            top: area.top().round() as i32,
            right: area.right().round() as i32,
            bottom: area.bottom().round() as i32,
        };
        let size = vec2(scan::RITUAL_COLUMNS as f32, scan::RITUAL_ROWS as f32) * cell;
        let area = pixels(egui::Rect::from_min_size(egui::pos2(left, top), size));
        let marks = ritual.goods.iter().map(|good| pixels(good.mark(cell))).collect();
        self.hotkeys.label(overlay::Labels { area, marks });
    }

    /// Adds the item checked in the ritual window to its list.
    fn price_hovered(&mut self) {
        let (Some(ritual), Some((at, text)), Some(item), Search::Done(Ok(answer))) =
            (&mut self.ritual, &self.hovered, &self.item, &self.search)
        else {
            return;
        };
        let (price, count, trend) = match answer {
            Answer::Exchange(quote) => (Some(quote.price), item.stack.unwrap_or(1), quote.trend()),
            Answer::Listings(found) => {
                let cheapest = found.listings.iter().find(|listing| !listing.bait);
                let price = cheapest.and_then(|l| trade::worth(&l.price, &self.market.prices));
                (price, 1, None)
            }
        };
        if price.is_none() {
            return;
        }
        let name = if item.name.is_empty() { &item.base } else { &item.name };
        let good = Good {
            stack: Stack { name: name.clone(), count, price, trend },
            others: Vec::new(),
            dearer: false,
            at: *at,
            size: (1, 1),
            copied: item.stack.is_none().then(|| text.clone()),
        };
        ritual.add(good);
        self.label();
    }

    /// Brings the guide to the zone the player is in, and shows it only in the campaign.
    fn follow(&mut self, dashboard: bool) {
        let Some(session) = &mut self.session else { return };
        // The Session tab shows the error if the log cannot be read.
        let _ = session.update();
        let area = session.area.as_deref().filter(|area| guide::in_campaign(area));
        let wanted = area.is_some();
        if let Some(area) = area
            && self.guide.enter(area)
        {
            log!("guide: {area}, {}", self.guide.stop().name);
            if dashboard {
                self.tab = Tab::Guide;
            }
            self.save_guide();
        }
        if !dashboard && wanted != self.hotkeys.is_open(Window::Guide) {
            if wanted {
                self.hotkeys.show(Window::Guide, None);
            } else {
                self.hotkeys.hide(Window::Guide);
            }
        }
    }

    fn save_guide(&mut self) {
        if let Err(error) = self.guide.save() {
            log!("cannot save the place in the guide: {error:#}");
            self.status = Some(format!("Cannot save the place in the guide: {error:#}"));
        }
    }

    fn record(&mut self, taken: Instant, gold: Option<u64>, xp: Option<f64>) {
        if let Some(session) = &mut self.session {
            // Brings in level-ups. The Session tab shows the error if the log cannot be read.
            let _ = session.update();
            let player = &self.settings.character;
            let logged = session.levels.get(player).copied().unwrap_or(0);
            let level = self.settings.level.max(logged);
            session.record(taken, gold, xp, player, level, overlay::ticks());
        }
    }

    fn keep(&mut self, reading: Reading) {
        let mut found = Vec::new();
        if let Some(gold) = reading.gold {
            found.push(format!("{} gold", thousands(gold as f64)));
        }
        if let Some(xp) = reading.xp {
            found.push(format!("XP bar {:.1}%", xp * 100.0));
        }
        self.record(reading.taken, reading.gold, reading.xp);
        let mut window = Window::Session;
        let mut error = reading.error;
        self.replaced = None;
        if let Some((kind, stacks)) = reading.stash {
            let now = stash::unix_time();
            let (name, before) = self.tracker.record(&reading.league, kind, stacks.clone(), now);
            if let Some(session) = &mut self.session {
                session.record_stash(&name, &stacks);
            }
            found.push(format!("{name} tab"));
            self.replaced = before.map(|tab| (name, tab));
            if let Err(e) = self.store_stash(&reading.league) {
                error = Some(e.context("Cannot save the stash value"));
            }
            window = Window::Stash;
        }
        self.tab = Tab::of(window);
        self.hotkeys.show(window, None);
        self.store_session();
        self.status = Some(match (error, found.is_empty()) {
            (Some(error), _) => format!("{error:#}"),
            (None, false) => format!("Read: {}", found.join(", ")),
            (None, true) => format!(
                "Found nothing to read. Open {}your inventory, and keep the cursor off items.",
                if stash::ON { "a special stash tab or " } else { "" }
            ),
        });
    }

    /// The user says the last reading was not of the tab it replaced.
    fn separate_tab(&mut self) {
        let Some((name, before)) = self.replaced.take() else { return };
        let Some(new) = self.tracker.separate(&self.league, &name, before) else { return };
        let tabs = self.tracker.tabs(&self.league);
        if let (Some(session), Some(tab)) = (&mut self.session, tabs.and_then(|t| t.get(&new))) {
            session.correct_stash(&new, &tab.stacks);
        }
        self.status = Some(format!("Saved as {new}"));
        self.save_stash();
        self.store_session();
    }

    fn store_stash(&mut self, league: &str) -> anyhow::Result<()> {
        self.worth.record(&self.tracker, league, today());
        self.tracker.save()?;
        self.worth.save()
    }

    fn save_stash(&mut self) {
        if let Err(error) = self.store_stash(&self.league.clone()) {
            self.status = Some(format!("Cannot save the stash value: {error:#}"));
        }
    }

    /// Writes the running session to the history, so little is lost if the app is stopped.
    fn store_session(&mut self) {
        let Some(session) = &mut self.session else { return };
        // The Session tab shows the error if the log cannot be read.
        let _ = session.update();
        session::remember(&mut self.history, session.summary(overlay::ticks()));
        self.maps.merge(session.played(&self.settings.character, overlay::ticks()));
        let saved = save_json(HISTORY_FILE, &self.history).and_then(|()| self.maps.save());
        if let Err(error) = saved {
            log!("cannot save the session: {error:#}");
            self.status = Some(format!("Cannot save the session: {error:#}"));
        }
    }

    /// Waits for the trade data if an item was copied before it arrived.
    fn read_copied(&mut self) {
        let Some(db) = &self.db else { return };
        let Some(text) = self.copied.take() else { return };
        self.search = Search::Idle;
        self.search_number += 1;
        self.item = item::parse(&text, db);
        match &mut self.item {
            Some(item) => {
                log!("item: {item:?}");
                self.notice = None;
                trade::select_defaults(item);
                self.start_search();
                self.first_try = true;
            }
            None => {
                self.notice = Some("The game copied something that is not an item.".to_owned());
                self.details = true;
            }
        }
    }

    fn start_search(&mut self) {
        let Some(item) = &self.item else { return };
        self.search_number += 1;
        self.search = Search::Running;
        (self.first_try, self.left_out) = (false, false);
        self.listings = LISTINGS;
        self.answer_height = 0.0;
        let query = trade::query(item, self.tolerance);
        log!("search {} in {}: {query}", self.search_number, self.league);
        let _ = self.requests.send(Request::Search {
            number: self.search_number,
            league: self.league.clone(),
            query,
            unique: item.rarity == "Unique",
            exchange: sold_on_exchange(item).then(|| item.base.clone()),
        });
    }

    /// The strip at the top of a window over the game.
    fn strip(&mut self, ui: &mut egui::Ui, window: Window) {
        let windows: Vec<_> = [
            (Window::Price, "Price"),
            (Window::Stash, "Stash"),
            (Window::Session, "Session"),
            (Window::League, "League"),
        ]
        .into_iter()
        .filter(|(other, _)| stash::ON || *other != Window::Stash)
        // The price check shows nothing but itself.
        .filter(|(other, _)| window != Window::Price || *other == Window::Price)
        .collect();
        let doors: Vec<_> = windows
            .iter()
            .map(|&(other, label)| match self.hotkeys.is_open(other) {
                _ if other == window => (label, theme::Door::Here),
                true => (label, theme::Door::Open),
                false => (label, theme::Door::Closed),
            })
            .collect();
        let (clicked, strip) = theme::doors(ui, &doors);
        self.drag(window, &strip);
        if let Some(i) = clicked {
            if doors[i].1 == theme::Door::Open {
                self.hotkeys.hide(windows[i].0);
            } else {
                self.hotkeys.show(windows[i].0, Some(window));
            }
        }
        let corner =
            strip.rect.with_min_x(strip.rect.right() - 98.0).with_max_y(ui.min_rect().top() + 30.0);
        let layout = Layout::right_to_left(Align::Center);
        // Not a scope, which would move the page up to right below it.
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(corner).layout(layout));
        ui.spacing_mut().item_spacing.x = 4.0;
        if theme::close(ui).on_hover_text("Close (Esc closes all)").clicked() {
            self.hotkeys.hide(window);
        }
        if window != Window::Price
            && theme::key(ui, "Home").on_hover_text("Open the dashboard").clicked()
        {
            self.tab = Tab::Home;
            self.hotkeys.show_dashboard(true);
        }
    }

    /// Moves the window along with the mouse, and remembers where it was left. Windows' own way of
    /// dragging would take focus from the game.
    fn drag(&mut self, window: Window, handle: &egui::Response) {
        let mouse = overlay::cursor();
        if handle.drag_started() {
            let (x, y) = self.hotkeys.position(window);
            self.grip = Some((mouse.0 - x, mouse.1 - y));
        }
        let Some(grip) = self.grip.filter(|_| handle.dragged() || handle.drag_stopped()) else {
            return;
        };
        let place = (mouse.0 - grip.0, mouse.1 - grip.1);
        self.hotkeys.move_to(window, place);
        if handle.drag_stopped() {
            self.grip = None;
            self.settings.places[window as usize] = Some(place);
            self.save_settings();
        }
    }

    fn league_choice(&mut self, ui: &mut egui::Ui) {
        if self.leagues.is_empty() {
            return;
        }
        let before = self.league.clone();
        let menu = egui::ComboBox::from_id_salt("league")
            .selected_text(&self.league)
            .width(ui.available_width() - 16.0)
            .show_ui(ui, |ui| {
                for league in &self.leagues {
                    ui.selectable_value(&mut self.league, league.clone(), league);
                }
            });
        theme::polish(ui, &menu.response);
        if self.league != before {
            save_league(&self.league);
            self.start_search();
        }
    }

    fn price_tab(&mut self, ui: &mut egui::Ui) {
        let (check, read) = (self.settings.check.label(), self.settings.read.label());
        if self.ritual.is_some() {
            if !self.details {
                return self.ritual_list(ui, &check);
            }
            if theme::key(ui, "Back to the ritual list").clicked() {
                self.details = false;
            }
        }
        if let Some(error) = self.load_error.clone() {
            theme::section(ui, |ui| {
                ui.colored_label(theme::ERROR, error);
                if theme::main_button(ui, true, "Try again").clicked() {
                    self.load_error = None;
                    let _ = self.requests.send(Request::Load);
                }
            });
            return;
        }
        if self.db.is_none() {
            theme::section(ui, |ui| waiting(ui, "Loading trade data"));
            return;
        }
        let Some(item) = &mut self.item else {
            theme::title(ui, &["Ready"], theme::TEXT);
            theme::section(ui, |ui| {
                ui.vertical_centered(|ui| {
                    if let Some(notice) = &self.notice {
                        ui.label(notice);
                    }
                    ui.label(format!("In game, hover an item and press {check}."));
                    ui.label(
                        "With the mouse off items, the same keys price an open ritual window or the rewards of an expedition.",
                    );
                    if stash::ON {
                        ui.label(format!("For a stash tab, press {read}."));
                    }
                    theme::divider(ui);
                    ui.colored_label(
                        theme::MUTED,
                        "The game must run in Windowed or Windowed Fullscreen mode.",
                    );
                    ui.add_space(6.0);
                    // Grinding Gear Games asks for this sentence.
                    ui.colored_label(theme::MUTED, NOT_AFFILIATED);
                });
            });
            return;
        };

        let names = [item.name.as_str(), item.base.as_str()];
        let names = if item.name.is_empty() { &names[1..] } else { &names[..] };
        // "Thaumaturgic Flux (Level 17)" is too long for one line.
        let levelled = names[0].strip_suffix(')').and_then(|name| name.split_once(" ("));
        let levelled = levelled.map(|(name, level)| [name, level]);
        let names = levelled.as_ref().map_or(names, |names| &names[..]);
        theme::title(ui, names, theme::rarity(&item.rarity));
        let deadly = &mut self.settings.deadly;
        let before = deadly.len();
        theme::section(ui, |ui| item_details(ui, item, &mut self.tolerance, deadly));
        if deadly.len() != before {
            self.save_settings();
        }
        let Some(item) = &self.item else { return };

        ui.add_space(4.0);
        // An exchange price is already the whole answer.
        let exchange = matches!(self.search, Search::Done(Ok(Answer::Exchange(_))));
        let fits = trade::cost(item) <= trade::MAX_COST;
        if !fits {
            ui.colored_label(
                theme::MUTED,
                "Too many filters for a search without login. Clear some, or open it on the trade site.",
            );
        }
        let running = !matches!(self.search, Search::Done(_));
        let mut height = 0.0;
        theme::section(ui, |ui| {
            if !running {
                ui.set_min_height(self.answer_height);
            }
            self.results(ui);
            height = ui.min_rect().height();
        });
        if running {
            self.answer_height = height;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if fits && !exchange && theme::key(ui, "Search again").clicked() {
                self.start_search();
            }
            let Some(item) = &self.item else { return };
            if theme::key(ui, "Trade site").on_hover_text("Open it in your browser").clicked() {
                let query = trade::query(item, self.tolerance);
                overlay::open_url(&trade::site_url(&self.league, &query));
            }
            if theme::key(ui, "Wiki").on_hover_text("Open it in your browser").clicked() {
                let name = match item.rarity.as_str() {
                    "Unique" if !item.name.is_empty() => &item.name,
                    _ => item.base.split(" (").next().unwrap_or_default(),
                };
                overlay::open_url(&trade::wiki_url(name));
            }
        });
    }

    /// The ritual window's items by price, the highest first.
    fn ritual_list(&mut self, ui: &mut egui::Ui, check: &str) {
        let Some(ritual) = &self.ritual else { return };
        let mut goods: Vec<_> = ritual.goods.iter().collect();
        goods.sort_by(|a, b| b.stack.value().divine.total_cmp(&a.stack.value().divine));
        if goods.is_empty() {
            ui.label("Nothing recognised.");
        }
        for good in &goods {
            let price = match good.stack.price {
                Some(_) => theme::bold(good.price(), 17.0).color(theme::GOLD_LIT),
                None => RichText::new(good.price()).color(theme::MUTED),
            };
            let name = good.short_name();
            let row = theme::row(ui, &[(0.0, name.as_str().into()), (0.7, price)]);
            // Longer names are cut off.
            if good.others.is_empty() && name.chars().count() <= 24 {
                continue;
            }
            let hover = ui.interact(row, ui.scope_id().with(good.at), egui::Sense::hover());
            hover.on_hover_ui(|ui| {
                ui.label(&good.stack.name);
                for other in &good.others {
                    ui.label(format!("or {}: {}", other.name, short_price(other.value())));
                }
            });
        }
        if goods.iter().any(|good| !good.others.is_empty()) {
            let text = "? Several omens look like this. The highest price is shown.";
            ui.colored_label(theme::MUTED, text);
        }
        if goods.iter().any(|good| good.dearer) {
            let text = "+ A better version looks the same and costs more.";
            ui.colored_label(theme::MUTED, text);
        }
        if let (Some(_), Some(item)) = (&self.hovered, &self.item) {
            let name = if item.name.is_empty() { &item.base } else { &item.name };
            match &self.search {
                Search::Idle | Search::Running => {
                    ui.label(format!("Pricing {name}..."));
                }
                Search::Done(Err(error)) => {
                    ui.colored_label(theme::ERROR, format!("{error:#}"));
                }
                Search::Done(Ok(Answer::Listings(found))) if found.listings.is_empty() => {
                    ui.label(format!("No listings match {name}."));
                }
                Search::Done(Ok(_)) => {}
            }
            if theme::key(ui, "Details of the last item").clicked() {
                self.details = true;
            }
        }
        if ritual.unknown > 0 {
            let text = format!("No price on it? Hover it and press {check}.");
            ui.colored_label(theme::MUTED, text);
        }
    }

    /// The prices on the items in the ritual window. All but these places is cut away.
    fn labels(&self, ui: &mut egui::Ui) {
        let Some(ritual) = &self.ritual else { return };
        let cell = ritual.grid.cell;
        let scale = ui.ctx().pixels_per_point();
        for good in &ritual.goods {
            let area = good.mark(cell);
            let area = egui::Rect::from_min_max(area.min / scale, area.max / scale);
            let rich = good.stack.value().divine >= 1.0;
            theme::price_label(ui, area, &good.price(), 0.2 * cell / scale, rich);
        }
    }

    /// As high as the answer will most likely be.
    fn searching(&self, ui: &mut egui::Ui) {
        let exchange = self.item.as_ref().is_some_and(sold_on_exchange);
        ui.vertical_centered(|ui| {
            ui.label(if exchange { "Currency exchange price" } else { "Cheapest listing" });
            theme::price(ui, "...");
            ui.colored_label(theme::MUTED, "Searching");
            if exchange {
                // The change in 7 days, or where the price is from.
                ui.label("");
            }
        });
        if !exchange {
            ui.add_space(4.0);
            theme::row_header(ui, &[(0.0, "Price"), (0.45, "Item level"), (0.72, "Listed")]);
            for _ in 0..self.listings {
                theme::row(ui, &[]);
            }
        }
    }

    fn results(&self, ui: &mut egui::Ui) {
        let results = match &self.search {
            Search::Idle | Search::Running => return self.searching(ui),
            Search::Done(Err(error)) => {
                ui.colored_label(theme::ERROR, format!("{error:#}"));
                return;
            }
            Search::Done(Ok(Answer::Exchange(price))) => return self.exchange(ui, *price),
            Search::Done(Ok(Answer::Listings(results))) => results,
        };
        if results.listings.is_empty() {
            ui.label(match results.total {
                0 if self.item.as_ref().is_some_and(sold_on_exchange) => {
                    "poe.ninja has no price for this, and nobody lists it for sale right now."
                }
                0 => "No listings match. Clear a mod or accept lower rolls.",
                _ => {
                    "The cheapest matches are all uniques. Select different mods or the exact base."
                }
            });
            return;
        }
        let total = match results.total {
            // The site stops counting here.
            100_000.. => "100,000+".to_owned(),
            total => total.to_string(),
        };
        let baits = results.listings.iter().filter(|listing| listing.bait).count();
        ui.vertical_centered(|ui| {
            ui.label(if baits > 0 { "Cheapest believable listing" } else { "Cheapest listing" });
            theme::price(ui, &results.listings[baits].price);
            ui.colored_label(theme::MUTED, format!("{total} listings match"));
            if baits > 0 {
                let text = "The grey prices are far below the rest, most likely bait.";
                ui.colored_label(theme::MUTED, text);
            }
            if self.left_out {
                let text =
                    "Nobody sells one with these runes and bonuses. This is the price without.";
                ui.colored_label(theme::MUTED, text);
            }
        });
        ui.add_space(4.0);
        theme::row_header(ui, &[(0.0, "Price"), (0.45, "Item level"), (0.72, "Listed")]);
        for listing in results.listings.iter().take(self.listings) {
            let level = match listing.item_level {
                0 => "-".to_owned(),
                level => level.to_string(),
            };
            let mut price = theme::bold(&listing.price, 16.0).color(theme::GOLD_LIT);
            if listing.bait {
                price = price.color(theme::MUTED);
            }
            theme::row(
                ui,
                &[(0.0, price), (0.45, level.into()), (0.72, listing.listed.as_str().into())],
            );
        }
    }

    fn exchange(&self, ui: &mut egui::Ui, quote: Quote) {
        let (price, trend) = (quote.price, quote.trend());
        let stack = self.item.as_ref().and_then(|item| item.stack).unwrap_or(1);
        ui.vertical_centered(|ui| {
            if stack > 1 {
                ui.label(theme::bold(format!("Your stack of {stack}"), 17.0));
                theme::price(ui, &price_text(price * f64::from(stack)));
                ui.label(theme::bold(format!("{} each", price_text(price)), 17.0));
            } else {
                ui.label("Currency exchange price");
                theme::price(ui, &price_text(price));
            }
            if let Some(trend) = trend {
                ui.colored_label(
                    trend_color(trend),
                    format!("{trend:+.1}% against divine in 7 days"),
                );
            }
            ui.colored_label(theme::MUTED, "From poe.ninja, up to an hour old");
        });
    }

    fn market_tab(&mut self, ui: &mut egui::Ui) {
        if self.league.is_empty() {
            theme::section(ui, |ui| waiting(ui, "Loading the leagues"));
            return;
        }
        let market = &mut self.market;
        if market.league != self.league {
            let (search, category) = (std::mem::take(&mut market.search), market.category);
            *market = Market { league: self.league.clone(), search, category, ..Market::default() };
        }
        // The dashboard also draws itself while it is hidden.
        if self.hotkeys.is_shown(None) {
            if market.is_stale() {
                market.asked = true;
                let _ = self.requests.send(Request::Prices(self.league.clone()));
            }
            // Keeps the age right, and the prices fresh.
            ui.ctx().request_repaint_after(Duration::from_secs(60));
        }

        theme::title(ui, &["Market"], theme::TEXT);
        if let Some(error) = &market.error {
            let mut again = false;
            theme::section(ui, |ui| {
                ui.colored_label(theme::ERROR, error);
                again = theme::main_button(ui, true, "Try again").clicked();
            });
            if again {
                market.error = None;
                ui.ctx().request_repaint();
            }
        }
        let Some(loaded) = market.loaded else {
            if market.asked {
                theme::section(ui, |ui| waiting(ui, "Loading the prices"));
            }
            return;
        };
        ui.horizontal(|ui| {
            if let Some(divine) = market.prices.get("Divine Orb") {
                let rate = format!("= {} exalted", thousands(divine.price.exalted));
                for (text, name) in [("1 divine", "Divine Orb"), (&rate, "Exalted Orb")] {
                    ui.label(theme::bold(text, 18.0));
                    let (area, _) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
                    item_picture(ui, area, &mut self.pictures, &market.pictures, name);
                }
            }
            let loaded = match loaded.elapsed().as_secs() {
                0..60 => "Loaded just now".to_owned(),
                seconds => format!("Loaded {} ago", age(seconds)),
            };
            ui.colored_label(theme::MUTED, format!("{loaded}, from poe.ninja"));
        });
        let hint = match market.category {
            "" => "Search for an item...".to_owned(),
            category => format!("Search in {category}..."),
        };
        let search = egui::TextEdit::singleline(&mut market.search)
            .hint_text(hint)
            .desired_width(f32::INFINITY);
        ui.add(search);
        let filled = |label: &str| market.prices.values().any(|quote| quote.category == label);
        let labels = trade::EXCHANGE_CATEGORIES.map(|(_, label)| label);
        ui.horizontal_wrapped(|ui| {
            for category in [""].into_iter().chain(labels.into_iter().filter(|c| filled(c))) {
                let label = if category.is_empty() { "Overview" } else { category };
                let on = market.category == category;
                let response = ui.add(egui::Button::selectable(on, label));
                if on {
                    theme::polish(ui, &response);
                }
                if response.clicked() {
                    market.category = category;
                }
            }
        });
        ui.add_space(4.0);

        let market = &self.market;
        let favourites = &self.settings.favourites;
        let pictures = &mut self.pictures;
        let mut clicked = None;
        if market.search.trim().is_empty() && market.category.is_empty() {
            theme::section(ui, |ui| {
                ui.label("Favourites");
                if favourites.is_empty() {
                    let hint = "Search for an item and click its gem to keep it here.";
                    ui.colored_label(theme::MUTED, hint);
                    return;
                }
                let mut rows: Vec<_> = favourites
                    .iter()
                    .map(|name| (name.as_str(), market.prices.get(name).copied()))
                    .collect();
                let worth = |quote: Option<Quote>| quote.map_or(-1.0, |q| q.price.divine);
                rows.sort_by(|a, b| worth(b.1).total_cmp(&worth(a.1)));
                clicked = market_rows(ui, "favourites", &rows, favourites, pictures, market);
            });
            ui.add_space(4.0);
            let [rising, falling] = market.movers();
            ui.columns(2, |columns| {
                for (ui, (label, movers)) in
                    columns.iter_mut().zip([("Rising", rising), ("Falling", falling)])
                {
                    theme::section(ui, |ui| {
                        ui.label(label);
                        let rows: Vec<_> = movers.into_iter().map(|(n, q)| (n, Some(q))).collect();
                        if rows.is_empty() {
                            ui.colored_label(theme::MUTED, "Nothing in the last 7 days.");
                        } else if let Some(name) =
                            market_rows(ui, label, &rows, favourites, pictures, market)
                        {
                            clicked = Some(name);
                        }
                    });
                }
            });
        } else {
            theme::section(ui, |ui| {
                let rows: Vec<_> = market.found().into_iter().map(|(n, q)| (n, Some(q))).collect();
                if rows.is_empty() {
                    ui.label(match market.category {
                        "" => "Nothing on the currency exchange has that in its name.".to_owned(),
                        category => format!("Nothing in {category} has that in its name."),
                    });
                    ui.colored_label(theme::MUTED, "Equipment and uniques are not sold there.");
                } else {
                    clicked = market_rows(ui, "found", &rows, favourites, pictures, market);
                }
            });
        }
        if let Some(name) = clicked {
            if !self.settings.favourites.remove(&name) {
                self.settings.favourites.insert(name);
            }
            self.save_settings();
        }
    }

    fn maps_tab(&mut self, ui: &mut egui::Ui) {
        let player = &self.settings.character;
        if self.hotkeys.is_shown(None)
            && let Some(session) = &mut self.session
        {
            // The Session page shows the error if the log cannot be read.
            let _ = session.update();
            self.maps.merge(session.played(player, overlay::ticks()));
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        theme::title(ui, &["Maps"], theme::TEXT);
        ui.horizontal(|ui| {
            for (days, label) in [(Some(1), "Today"), (Some(7), "7 days"), (None, "All")] {
                if theme::gem_toggle(ui, self.maps_days == days, label) {
                    self.maps_days = days;
                }
            }
        });
        let maps = self.maps.of_days(self.maps_days, today());
        if maps.is_empty() {
            theme::section(ui, |ui| {
                ui.label("No maps in this time.");
                let hint = "Start the game, and the maps still in its log show up here.";
                ui.colored_label(theme::MUTED, hint);
            });
            return;
        }
        if let Some(averages) = maps::averages(&maps) {
            theme::section(ui, |ui| map_averages(ui, &averages));
            ui.add_space(4.0);
        }
        theme::section(ui, |ui| {
            theme::row_header(
                ui,
                &[
                    (0.0, "Area"),
                    (0.36, "Level"),
                    (0.47, "Time"),
                    (0.6, "Deaths"),
                    (0.72, "XP"),
                    (0.87, "Gold"),
                ],
            );
            for map in &maps {
                let deaths = match map.deaths {
                    None => "-".into(),
                    Some(0) => RichText::new("0").color(theme::MUTED),
                    Some(deaths) => theme::bold(deaths.to_string(), 15.0).color(theme::ERROR),
                };
                theme::row(
                    ui,
                    &[
                        (0.0, map.name.as_str().into()),
                        (0.36, map.level.to_string().into()),
                        (0.47, theme::bold(clock(Duration::from_secs(map.seconds)), 15.0)),
                        (0.6, deaths),
                        (0.72, share(map.xp, compact).into()),
                        (0.87, share(map.gold, compact).into()),
                    ],
                );
            }
            if maps.iter().any(|map| [map.xp, map.gold].iter().flatten().any(|s| s.guess)) {
                ui.colored_label(theme::MUTED, GUESSED);
            }
        });
        if player.is_empty() {
            let hint = "Pick your character on the Session page to count deaths.";
            ui.colored_label(theme::MUTED, hint);
        }
        let hint = "The averages leave out side areas, castles, trials and visits under a minute. XP and gold are known only for maps in which they were read.";
        ui.colored_label(theme::MUTED, hint);
    }

    /// The player's progress at a glance.
    fn home_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(session) = &mut self.session {
            // The Session page shows the error if the log cannot be read.
            let _ = session.update();
            // Rarely if it cannot be seen during play: this also runs while the dashboard is hidden.
            let pause = if self.settings.second_screen { 1 } else { 10 };
            ui.ctx().request_repaint_after(Duration::from_secs(pause));
            // Kept in the settings, as the log only names it when the character gains a level.
            let class = session.classes.get(&self.settings.character);
            if let Some(class) = class.filter(|class| **class != self.settings.class) {
                self.settings.class = class.clone();
                self.save_settings();
            }
        }
        let class = self.settings.class.as_str();
        let portrait = pictures::portrait(class).and_then(|at| self.pictures.get(ui.ctx(), &at));
        let level = format!("Level {} {class}", self.settings.level);
        let title =
            |ui: &mut egui::Ui| match (self.settings.character.as_str(), self.settings.level) {
                ("", 0) => theme::title(ui, &["Your progress"], theme::TEXT),
                ("", _) => theme::title(ui, &[level.trim_end()], theme::TEXT),
                (name, 0) => theme::title(ui, &[name], theme::TEXT),
                (name, _) => theme::title(ui, &[name, level.trim_end()], theme::TEXT),
            };
        match portrait {
            Some(portrait) => {
                ui.horizontal(|ui| {
                    theme::medallion(ui, portrait);
                    ui.vertical(|ui| {
                        ui.add_space(14.0);
                        title(ui);
                    });
                });
            }
            None => title(ui),
        }
        let current = self.session.as_ref().map(|s| s.summary(overlay::ticks()));
        let started = current.as_ref().map(|s| s.started);
        let past = self.history.iter().filter(|s| Some(s.started) != started);
        let sessions: Vec<_> = past.chain(&current).filter(|s| s.maps > 0).collect();
        let Some(last) = sessions.last() else {
            theme::section(ui, |ui| {
                ui.label("Your maps and playtime show up here once you play.");
                ui.label(format!(
                    "In the game, press {} over an item for its price, and {} to read your gold and XP.",
                    self.settings.check.label(),
                    self.settings.read.label()
                ));
            });
            self.stash_chart(ui);
            return;
        };
        theme::section(ui, |ui| recent_days(ui, &sessions));
        ui.add_space(4.0);
        let or_dash = |text: Option<String>| text.unwrap_or("-".to_owned());
        let session_facts = |ui: &mut egui::Ui| {
            ui.label(if current.is_some() { "This session" } else { "Last session" });
            let latest = self.session.as_ref().and_then(|s| s.latest(overlay::ticks()));
            if let Some((run, time, _)) = latest {
                let time = theme::bold(clock(time), 15.0);
                theme::row(ui, &[(0.0, run.name.as_str().into()), (0.6, time)]);
            }
            for (label, value) in with_profit(&[
                ("Maps", last.maps.to_string()),
                ("Time in maps", clock(Duration::from_secs(last.map_seconds))),
                ("XP per hour", or_dash(last.xp_per_hour.map(xp_change))),
                ("Gold per hour", or_dash(last.gold_per_hour.map(signed))),
                ("Profit", or_dash(last.profit.map(divine_change))),
            ]) {
                theme::row(ui, &[(0.0, (*label).into()), (0.6, theme::bold(value, 15.0))]);
            }
        };
        if stash::ON {
            ui.columns(2, |columns| {
                theme::section(&mut columns[0], session_facts);
                theme::section(&mut columns[1], |ui| self.stash_summary(ui));
            });
        } else {
            theme::section(ui, session_facts);
        }
        ui.add_space(4.0);
        self.stash_chart(ui);
        self.past_sessions(ui, 5);
    }

    fn stash_chart(&self, ui: &mut egui::Ui) {
        if !stash::ON {
            return;
        }
        let days = self.worth.days(&self.league);
        let Some(&(first, _)) = days.first() else { return };
        theme::section(ui, |ui| {
            ui.label("Stash value over time, in divine");
            if days.len() < 2 {
                ui.colored_label(
                    theme::MUTED,
                    "The chart starts once you have read your stash on two different days.",
                );
                return;
            }
            let today = today();
            let points: Vec<_> = days
                .iter()
                .map(|(day, value)| theme::Point {
                    at: (day - first) as f32 / (today - first).max(1) as f32,
                    value: *value,
                    details: format!("{}\n{value:.2} divine", days_ago(today - day)),
                })
                .collect();
            theme::line(ui, &points, [&days_ago(today - first), "Today"]);
        });
        ui.add_space(4.0);
    }

    fn stash_summary(&self, ui: &mut egui::Ui) {
        ui.label("Stash value");
        let Some(tabs) = self.tracker.tabs(&self.league) else {
            let read = self.settings.read.label();
            ui.colored_label(
                theme::MUTED,
                format!("Open a stash tab in the game and press {read}."),
            );
            return;
        };
        theme::figure(ui, price_text(tabs.values().map(stash::Tab::value).sum()));
        let changes: Vec<f64> = tabs.values().filter_map(stash::Tab::change).collect();
        if !changes.is_empty() {
            let change = changes.iter().sum::<f64>();
            ui.colored_label(theme::MUTED, format!("{change:+.2} divine in 24 hours"));
        }
        let mut stacks: Vec<_> = tabs.values().flat_map(|tab| &tab.stacks).collect();
        stacks.sort_by(|a, b| b.value().divine.total_cmp(&a.value().divine));
        for stack in stacks.into_iter().take(3) {
            theme::row(
                ui,
                &[
                    (0.0, stack.name.as_str().into()),
                    (0.6, theme::bold(short_price(stack.value()), 15.0)),
                ],
            );
        }
    }

    fn stash_tab(&mut self, ui: &mut egui::Ui) {
        let Some(tabs) = self.tracker.tabs(&self.league) else {
            theme::section(ui, |ui| {
                ui.label(format!(
                    "Open a currency, essence, rune or other special stash tab and press {}. Do this once per tab.",
                    self.settings.read.label()
                ));
            });
            return;
        };
        let mut separate = false;
        if let Some((name, _)) = self.replaced.as_ref().filter(|(name, _)| tabs.contains_key(name))
        {
            let text = format!("That was another tab, not {name}");
            separate = theme::key(ui, &text).clicked();
        }
        let mut remove = None;
        let total: ExchangePrice = tabs.values().map(stash::Tab::value).sum();
        theme::title(ui, &["Stash value"], theme::TEXT);
        theme::section(ui, |ui| {
            ui.vertical_centered(|ui| {
                theme::figure(ui, price_text(total));
                let changes: Vec<f64> = tabs.values().filter_map(stash::Tab::change).collect();
                if !changes.is_empty() {
                    let change = changes.iter().sum::<f64>();
                    ui.colored_label(theme::MUTED, format!("{change:+.2} divine in 24 hours"));
                }
            });
        });
        ui.add_space(4.0);
        theme::section(ui, |ui| {
            theme::row_header(ui, &[(0.0, "Tab"), (0.33, "Value"), (0.56, "24 h"), (0.72, "Read")]);
            for (name, tab) in tabs {
                let change = tab.change().map_or("-".to_owned(), |c| format!("{c:+.2}"));
                let row = theme::row(
                    ui,
                    &[
                        (0.0, name.as_str().into()),
                        (0.33, theme::bold(short_price(tab.value()), 15.0)),
                        (0.56, change.into()),
                        (0.72, age(stash::unix_time().saturating_sub(tab.read_at())).into()),
                    ],
                );
                let corner = egui::Rect::from_min_max(row.right_top() - vec2(28.0, 0.0), row.max);
                if ui.put(corner, theme::close).on_hover_text("Forget this tab").clicked() {
                    remove = Some(name.clone());
                }
            }
        });
        ui.add_space(4.0);
        theme::section(ui, |ui| {
            let mut all: BTreeMap<&str, Stack> = BTreeMap::new();
            // Oldest first, so the newest price is the one that stays.
            let mut by_age: Vec<_> = tabs.values().collect();
            by_age.sort_by_key(|tab| tab.read_at());
            for stack in by_age.into_iter().flat_map(|tab| &tab.stacks) {
                let count = all.get(stack.name.as_str()).map_or(0, |known| known.count);
                all.insert(&stack.name, Stack { count: count + stack.count, ..stack.clone() });
            }
            stack_rows(ui, all.values());
        });
        ui.colored_label(
            theme::MUTED,
            "Values are from when each tab was read. Slots that take any item are not counted.",
        );
        if separate {
            self.separate_tab();
        }
        if let Some(name) = remove {
            self.tracker.remove(&self.league, &name);
            self.replaced = None;
            self.save_stash();
        }
    }

    fn session_tab(&mut self, ui: &mut egui::Ui, past: usize) {
        let Some(session) = &mut self.session else {
            theme::title(ui, &["Session"], theme::TEXT);
            theme::section(ui, |ui| {
                ui.label("Waiting for Path of Exile 2 to start.");
            });
            self.past_sessions(ui, past);
            return;
        };
        if let Err(error) = session.update() {
            theme::section(ui, |ui| {
                let log = session.log().display();
                ui.colored_label(theme::ERROR, format!("Cannot read {log}: {error}"));
            });
            return;
        }
        let logged = session.levels.get(&self.settings.character).copied().unwrap_or(0);
        // The log may lack the newest level, so it only ever raises what the user picked.
        let mut level_changed = logged > self.settings.level;
        self.settings.level = self.settings.level.max(logged);
        let mut track_changed = false;
        let runs: Vec<_> = session.runs(overlay::ticks()).collect();
        let total: Duration = runs.iter().map(|(_, time, _)| *time).sum();
        theme::title(ui, &["Time in maps"], theme::TEXT);
        theme::section(ui, |ui| {
            ui.vertical_centered(|ui| {
                theme::figure(ui, clock(total));
                let length = if session.begun() {
                    format!("Session length {}", clock(session.started.elapsed()))
                } else {
                    "The session starts with your first map".to_owned()
                };
                ui.colored_label(theme::MUTED, length);
                if let Some(average) = total.checked_div(runs.len() as u32) {
                    let average = clock(average);
                    ui.colored_label(theme::MUTED, format!("{average} average per map"));
                }
            });
        });
        ui.add_space(4.0);
        let read = self.settings.read.label();
        theme::section(ui, |ui| {
            gains(ui, session, runs.len(), &read);
            theme::divider(ui);
            track_changed |= track_choice(ui, &mut self.settings);
        });
        ui.add_space(4.0);
        theme::section(ui, |ui| level_changed |= xp_penalty(ui, session, &mut self.settings));
        ui.add_space(4.0);
        theme::section(ui, |ui| {
            if runs.is_empty() {
                ui.label("Enter a map to start timing. Towns and hideouts do not count.");
                return;
            }
            theme::row_header(
                ui,
                with_profit(&[
                    (0.0, "Area"),
                    (0.32, "Level"),
                    (0.44, "Time"),
                    (0.59, "XP"),
                    (0.75, "Gold"),
                    (0.88, "Profit"),
                ]),
            );
            for (run, time, profit) in &runs {
                let profit = profit.map_or("-".to_owned(), divine_change);
                let xp = match run.points {
                    Some(_) => share(run.points, compact),
                    None => share(run.xp, xp_change),
                };
                theme::row(
                    ui,
                    with_profit(&[
                        (0.0, run.name.as_str().into()),
                        (0.32, run.level.to_string().into()),
                        (0.44, theme::bold(clock(*time), 15.0)),
                        (0.59, xp.into()),
                        (0.75, share(run.gold, signed).into()),
                        (0.88, profit.into()),
                    ]),
                );
            }
            if runs.iter().any(|(run, ..)| [run.xp, run.gold].iter().flatten().any(|s| s.guess)) {
                ui.colored_label(theme::MUTED, GUESSED);
            }
        });
        drop(runs);
        if level_changed || track_changed {
            self.save_settings();
        }
        ui.add_space(4.0);
        if theme::main_button(ui, true, "Start new session").clicked() {
            self.store_session();
            self.maps.settle();
            if let Some(session) = &mut self.session {
                session.reset();
            }
        }
        ui.add_space(4.0);
        self.past_sessions(ui, past);
        ui.colored_label(
            theme::MUTED,
            format!(
                "Time comes from the game's Client.txt log, the rest from the screen when you press {read}{}. Neither leaves your computer.",
                if self.settings.track { " or open your inventory" } else { "" }
            ),
        );
        // Only while this tab is on screen: a hidden panel is never drawn.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    /// The dashboard has room for a list of every castle.
    fn league_tab(&mut self, ui: &mut egui::Ui, window: Option<Window>) {
        if self.league.is_empty() {
            theme::section(ui, |ui| waiting(ui, "Loading the leagues"));
            return;
        }
        let asked = self.castles_asked.as_ref().filter(|(league, _)| *league == self.league);
        let age = asked.map(|(_, at)| at.elapsed());
        let shown = self.hotkeys.is_shown(window);
        if shown && age.is_none_or(|age| age >= CASTLES_LIFETIME) {
            if age.is_none() {
                self.castles = None;
            }
            self.castles_asked = Some((self.league.clone(), Instant::now()));
            let _ = self.requests.send(Request::Castles(self.league.clone()));
        }
        if shown {
            let rest = CASTLES_LIFETIME.saturating_sub(age.unwrap_or_default());
            ui.ctx().request_repaint_after(rest);
        }

        theme::title(ui, &["Castles"], theme::TEXT);
        let castles = match &self.castles {
            None => {
                theme::section(ui, |ui| waiting(ui, "Loading the castles"));
                return;
            }
            Some(Err(error)) => {
                let mut again = false;
                theme::section(ui, |ui| {
                    ui.colored_label(theme::ERROR, format!("{error:#}"));
                    again = theme::main_button(ui, true, "Try again").clicked();
                });
                if again {
                    self.castles_asked = None;
                    ui.ctx().request_repaint();
                }
                return;
            }
            Some(Ok(None)) => {
                theme::section(ui, |ui| {
                    ui.label(format!("{} has no castles.", self.league));
                });
                return;
            }
            Some(Ok(Some(castles))) => castles,
        };
        theme::section(ui, |ui| {
            theme::row_header(
                ui,
                &[(0.0, "Faction"), (0.36, "Castles"), (0.56, "Attacked"), (0.78, "Destroyed")],
            );
            for count in castles::count(castles) {
                theme::row(
                    ui,
                    &[
                        (0.0, count.faction.into()),
                        (0.36, theme::bold(count.held.to_string(), 15.0)),
                        (0.56, count.attacked.to_string().into()),
                        (0.78, count.destroyed.to_string().into()),
                    ],
                );
            }
        });
        ui.add_space(4.0);
        theme::section(ui, |ui| {
            let attacked: Vec<_> = castles.iter().filter(|c| c.attacked()).collect();
            if attacked.is_empty() {
                ui.label("No castle is under attack.");
            } else {
                ui.label("Under attack, weakest first");
                castle_rows(ui, attacked);
            }
        });
        if window.is_none() {
            theme::section(ui, |ui| {
                ui.label("All castles, weakest first");
                castle_rows(ui, castles.iter().collect());
            });
        }
        ui.colored_label(
            theme::MUTED,
            "From the game's website, a few minutes behind the game. Refreshed every 4 minutes while this tab is open.",
        );
    }

    /// The small window that stays during play.
    fn tracker(&mut self, ui: &mut egui::Ui) {
        let area = ui.max_rect();
        let handle = ui.interact(area, ui.scope_id().with("move"), egui::Sense::drag());
        self.drag(Window::Tracker, &handle);
        theme::page(ui, ui.clip_rect());
        if let Some(session) = &mut self.session {
            // The Session window shows the error if the log cannot be read.
            let _ = session.update();
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        let latest = self.session.as_ref().and_then(|s| s.latest(overlay::ticks()));
        let mut close = false;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = theme::close(ui).on_hover_text("Turn off in Settings too").clicked();
                if let Some((_, time, _)) = latest {
                    ui.label(theme::bold(clock(time), 18.0));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let name = latest.map_or("No map yet", |(run, ..)| &run.name);
                    ui.add(egui::Label::new(theme::heading(name, 20.0)).truncate());
                });
            });
        });
        let rate = |gain: Option<Gain>| gain.and_then(|gain| gain.per_hour());
        let (xp, gold) = self.session.as_ref().map_or((None, None), |s| (rate(s.xp), rate(s.gold)));
        if xp.is_none() && gold.is_none() {
            let read = self.settings.read.label();
            let hint = if self.settings.track {
                "Open your inventory to track".to_owned()
            } else {
                format!("{read} twice for XP and gold")
            };
            ui.colored_label(theme::MUTED, hint);
        } else {
            let or_dash = |text: Option<String>| text.unwrap_or("-".to_owned());
            for (label, value) in
                [("XP per hour", xp.map(xp_change)), ("Gold per hour", gold.map(signed))]
            {
                ui.horizontal(|ui| {
                    ui.colored_label(theme::MUTED, label);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(theme::bold(or_dash(value), 16.0));
                    });
                });
            }
        }
        if let (level @ 1.., Some((run, ..))) = (self.settings.level, latest) {
            let (share, color) = xp_share(level, run.level);
            ui.colored_label(color, format!("{share} of full XP"));
        }
        if close {
            self.settings.tracker = false;
            self.save_settings();
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    /// The small window with what to do in this zone.
    fn guide(&mut self, ui: &mut egui::Ui) {
        let area = ui.max_rect();
        let handle = ui.interact(area, ui.scope_id().with("move"), egui::Sense::drag());
        self.drag(Window::Guide, &handle);
        theme::page(ui, ui.clip_rect());
        let mut close = false;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = theme::close(ui).on_hover_text("Turn off in Settings too").clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let name = theme::heading(&self.guide.stop().name, 20.0);
                    ui.add(egui::Label::new(name).truncate());
                });
            });
        });
        self.guide_place(ui);
        let by = std::mem::take(&mut self.scroll[Window::Guide as usize]);
        // Each stop starts at its top.
        let area = egui::ScrollArea::vertical().id_salt(std::ptr::from_ref(self.guide.stop()));
        area.auto_shrink(false).show(ui, |ui| {
            scroll_by(ui, by);
            guide_steps(ui, self.guide.stop());
        });
        if close {
            self.settings.guide = false;
            self.save_settings();
        }
    }

    /// Act and level, and buttons to go through the guide by hand.
    fn guide_place(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let stop = self.guide.stop();
            let mut place = format!("Act {}", stop.act);
            if !stop.level.is_empty() {
                place += &format!(", level {}", stop.level);
            }
            if stop.waypoint {
                place += ", waypoint";
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (label, next) in [("Next", true), ("Back", false)] {
                    if theme::key(ui, label).clicked() {
                        self.guide.turn(next);
                        self.save_guide();
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let place = RichText::new(place).color(theme::MUTED);
                    ui.add(egui::Label::new(place).truncate());
                });
            });
        });
        ui.add_space(4.0);
    }

    fn guide_tab(&mut self, ui: &mut egui::Ui) {
        theme::title(ui, &[&self.guide.stop().name], theme::TEXT);
        theme::section(ui, |ui| {
            self.guide_place(ui);
            guide_steps(ui, self.guide.stop());
        });
        let text = if self.settings.guide {
            "Turns to the zone you enter, as the game's own log file names it. Back and Next correct it."
        } else {
            "Turn the guide on in Settings to have it follow you through the zones."
        };
        ui.colored_label(theme::MUTED, text);
    }

    /// The newest `count`.
    fn past_sessions(&self, ui: &mut egui::Ui, count: usize) {
        let current = self.session.as_ref().map(|s| s.summary(overlay::ticks()).started);
        let past = self.history.iter().rev().filter(|s| Some(s.started) != current);
        let past: Vec<_> = past.take(count).collect();
        if past.is_empty() {
            return;
        }
        theme::section(ui, |ui| {
            theme::row_header(
                ui,
                with_profit(&[
                    (0.0, "Past"),
                    (0.16, "Length"),
                    (0.34, "Maps"),
                    (0.46, "XP/h"),
                    (0.62, "Gold/h"),
                    (0.81, "Profit"),
                ]),
            );
            for s in past {
                let or_dash = |text: Option<String>| RichText::new(text.unwrap_or("-".into()));
                theme::row(
                    ui,
                    with_profit(&[
                        (0.0, age(stash::unix_time().saturating_sub(s.started)).into()),
                        (0.16, clock(Duration::from_secs(s.seconds)).into()),
                        (0.34, s.maps.to_string().into()),
                        (0.46, or_dash(s.xp_per_hour.map(xp_change))),
                        (0.62, or_dash(s.gold_per_hour.map(signed))),
                        (0.81, or_dash(s.profit.map(|p| format!("{p:+.2}")))),
                    ]),
                );
            }
        });
    }

    fn save_settings(&mut self) {
        log!("settings: {}", settings_text(&self.settings));
        self.hotkeys.configure(config(&self.settings));
        if let Err(error) = self.settings.save() {
            log!("cannot save the settings: {error:#}");
            self.status = Some(format!("Cannot save the settings: {error:#}"));
        }
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        theme::title(ui, &["Settings"], theme::TEXT);
        theme::section(ui, |ui| {
            let settings = &mut self.settings;
            let (check, read) = (settings.check, settings.read);
            ui.label("Price the item under the cursor, or an open ritual window");
            // Shift would turn the game's Ctrl+C into something else.
            let simple =
                |modifiers: u32| modifiers & settings::MODIFIERS[2].0 != settings::MODIFIERS[2].0;
            hotkey_choice(ui, "check", &mut settings.check, read, simple);
            ui.add_space(4.0);
            ui.label(if stash::ON {
                "Read the stash tab, gold and XP"
            } else {
                "Read gold and XP"
            });
            hotkey_choice(ui, "read", &mut settings.read, check, |_| true);
            changed |= (check, read) != (settings.check, settings.read);
            theme::divider(ui);

            changed |= track_choice(ui, settings);
            theme::divider(ui);

            changed |= pad_choice(ui, &mut settings.pad, self.controller);
            theme::divider(ui);

            ui.label("Side of the game that windows open on, until you move them");
            ui.horizontal(|ui| {
                for (side, label) in [
                    (Side::AwayFromCursor, "Away from cursor"),
                    (Side::Left, "Left"),
                    (Side::Right, "Right"),
                ] {
                    if theme::gem_toggle(ui, settings.side == side, label) {
                        settings.side = side;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            ui.label("Text and window size");
            ui.horizontal(|ui| {
                for (size, label) in SIZES {
                    if theme::gem_toggle(ui, settings.size == size, label) {
                        settings.size = size;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            ui.label("Opacity of the windows over the game");
            ui.horizontal(|ui| {
                for opacity in OPACITIES {
                    if theme::gem_toggle(ui, settings.opacity == opacity, &format!("{opacity}%")) {
                        settings.opacity = opacity;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            if theme::key(ui, "Forget where I moved windows").clicked() {
                settings.places = overlay::Places::default();
                changed = true;
            }
            theme::divider(ui);
            if theme::gem_toggle(ui, settings.tracker, "Small tracker during play") {
                settings.tracker = !settings.tracker;
                changed = true;
            }
            if theme::gem_toggle(ui, settings.guide, "Leveling guide in the zones of the campaign")
            {
                settings.guide = !settings.guide;
                changed = true;
            }
            let label = "Second monitor: show everything in the dashboard there";
            if theme::gem_toggle(ui, settings.second_screen, label) {
                settings.second_screen = !settings.second_screen;
                changed = true;
            }
            if settings.second_screen {
                let text = if overlay::has_second_screen() {
                    "Nothing opens over the game. While it runs, the dashboard moves to the other monitor, and price checks and screen readings show up here."
                } else {
                    "Only one monitor is connected, so windows still open over the game."
                };
                ui.colored_label(theme::MUTED, text);
            }
            let label = "Open the dashboard when I am idle for 5 minutes or close the game";
            if theme::gem_toggle(ui, settings.dashboard, label) {
                settings.dashboard = !settings.dashboard;
                changed = true;
            }
            if theme::gem_toggle(ui, self.autostart, "Start with Windows, hidden") {
                match overlay::set_autostart(!self.autostart) {
                    Ok(()) => self.autostart = !self.autostart,
                    Err(e) => self.status = Some(format!("Windows refused the change: {e}")),
                }
            }
        });
        ui.add_space(4.0);
        theme::section(ui, |ui| {
            ui.label("Deadly waystone mods");
            if self.settings.deadly.is_empty() {
                ui.colored_label(
                    theme::MUTED,
                    format!(
                        "None yet. Hover a waystone, press {}, and click the gem next to a mod.",
                        self.settings.check.label()
                    ),
                );
            }
            let mut remove = None;
            for wording in &self.settings.deadly {
                if theme::gem_toggle(ui, true, wording) {
                    remove = Some(wording.clone());
                }
            }
            if let Some(wording) = remove {
                self.settings.deadly.remove(&wording);
                changed = true;
            }
        });
        if changed {
            self.save_settings();
        }
    }

    fn about_tab(&mut self, ui: &mut egui::Ui) {
        theme::title(ui, &[overlay::TITLE, &format!("Version {VERSION}")], theme::TEXT);
        theme::section(ui, |ui| {
            ui.label("Updates");
            match &self.update {
                Update::NotAsked => {}
                Update::Asking => waiting(ui, "Looking"),
                Update::Done(Ok(Some(newest))) if is_newer(newest, VERSION) => {
                    ui.colored_label(theme::GOOD, format!("Version {newest} is out."));
                }
                Update::Done(Ok(Some(_))) => {
                    ui.label("You have the newest version.");
                }
                Update::Done(Ok(None)) => {
                    ui.label("The app cannot look for updates while the project is private. Sign in to GitHub in your browser and compare the version on the download page.");
                }
                Update::Done(Err(error)) => {
                    ui.colored_label(theme::ERROR, format!("{error:#}"));
                }
            }
            ui.horizontal(|ui| {
                if theme::key(ui, "Look for updates").clicked()
                    && !matches!(self.update, Update::Asking)
                {
                    self.update = Update::Asking;
                    let _ = self.requests.send(Request::Update);
                }
                if theme::key(ui, "Open the download page").clicked() {
                    overlay::open_url(DOWNLOADS);
                }
            });
            ui.colored_label(
                theme::MUTED,
                "To update, quit the app, then start the newly downloaded file. Your settings and history stay.",
            );
        });
        ui.add_space(4.0);
        theme::section(ui, |ui| {
            ui.label("Found a problem? Send the log");
            ui.label("Open the log folder and send the file poe2-lens.log, and poe2-lens.old.log if there is one. Do it soon after the problem, and say about what time it happened.");
            if theme::key(ui, "Open the log folder").clicked()
                && let Some(dir) = log::dir()
            {
                overlay::open_folder(&dir);
            }
            ui.colored_label(
                theme::MUTED,
                "In it: what the app did and when, errors, items you priced, what it read from the screen, your settings, and your Windows version, processor, graphics card and monitors. Not in it: chat, names of characters and your Windows user name. The app never sends it by itself.",
            );
        });
        ui.add_space(4.0);
        theme::section(ui, |ui| {
            ui.label("Credits");
            ui.colored_label(
                theme::MUTED,
                "Prices from poe.ninja and the official trade site. Class portraits from poe2db.tw. Stash layout from saxe78/poe2pricer, digits from exalteye-poe2/exalt-eye and nokranger/poe-price-check, leveling guide from domistae/poe2-leveling with zone ids from Lailloken/Exile-UI (all MIT). Alegreya fonts by Juan Pablo del Peral (Open Font License).",
            );
            // Grinding Gear Games asks for this sentence.
            ui.colored_label(theme::MUTED, NOT_AFFILIATED);
        });
    }

    /// `window` is `None` for the dashboard.
    fn page(&mut self, ui: &mut egui::Ui, tab: Tab, window: Option<Window>) {
        let dashboard = window.is_none();
        if let Some(status) = &self.status {
            ui.colored_label(theme::MUTED, status);
            ui.add_space(4.0);
        }
        let by = std::mem::take(&mut self.scroll[window.map_or(Window::ALL.len(), |w| w as usize)]);
        let pad = self.settings.pad;
        let controller = self.controller.filter(|_| pad.hold != 0);
        let hints = if controller.is_some() { 32.0 } else { 0.0 };
        let area = egui::ScrollArea::vertical().id_salt(tab as u8).auto_shrink(false);
        let whole = ui.ctx().content_rect().height();
        let shown = area.max_height(ui.available_height() - hints).show(ui, |ui| {
            scroll_by(ui, by);
            match tab {
                Tab::Home => self.home_tab(ui),
                Tab::Price => self.price_tab(ui),
                Tab::Market => self.market_tab(ui),
                Tab::Stash => self.stash_tab(ui),
                Tab::Session => self.session_tab(ui, if dashboard { usize::MAX } else { 10 }),
                Tab::Maps => self.maps_tab(ui),
                Tab::Guide => self.guide_tab(ui),
                Tab::League => self.league_tab(ui, window),
                Tab::Settings => self.settings_tab(ui),
                Tab::About => self.about_tab(ui),
            }
        });
        if let Some(window @ Window::Price) = window {
            let window_width = window.size().0;
            let around = whole - shown.inner_rect.height();
            let wide =
                if self.ritual.is_some() && !self.details { LIST_WIDTH } else { window_width };
            let over = self.hotkeys.fit_price(wide, shown.content_size.y + around);
            let narrower = (ui.ctx().content_rect().width() - wide).abs() > 2.0;
            // Too long for the screen: rather fewer listings than having to scroll.
            let shorten = over > 0.0 && self.item.is_some() && self.listings > 3;
            if shorten {
                self.listings -= 1;
                self.answer_height = 0.0;
                ui.ctx().request_repaint();
            }
            let wanted = shown.content_size.y + around - over.max(0.0);
            if !self.unseen || shorten || narrower || (whole - wanted).abs() > 2.0 {
                self.ready = false;
            } else if self.ready {
                self.hotkeys.reveal_price();
                self.unseen = false;
            } else {
                // Only the next frame is sure to find this one on the window.
                self.ready = true;
                ui.ctx().request_repaint();
            }
        }
        let Some(controller) = controller else { return };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            const UP_DOWN: u16 = 0x1 | 0x2;
            const B: u16 = 0x2000;
            let mut hint = |buttons: &[u16], label: &str| {
                for button in buttons {
                    theme::button_icon(ui, *button, controller);
                }
                ui.colored_label(theme::MUTED, label);
                ui.add_space(12.0);
            };
            if dashboard && self.settings.second_screen {
                // The game has the focus, so the button must be held.
                hint(&[pad.hold, UP_DOWN], "Page");
                hint(&[pad.hold, theme::STICK_MOVES], "Scroll");
            } else if dashboard {
                hint(&[UP_DOWN], "Page");
                hint(&[theme::STICK_MOVES], "Scroll");
                hint(&[B], "Close");
            } else {
                hint(&[pad.hold, theme::STICK_MOVES], "Scroll");
                hint(&[pad.hold, pad.close], "Close");
            }
        });
    }

    /// One of the windows over the game.
    fn window(&mut self, ui: &mut egui::Ui, window: Window) {
        if window == Window::Labels {
            return self.labels(ui);
        }
        let frame = Frame::new()
            .fill(theme::BACKGROUND)
            .inner_margin(egui::Margin::symmetric(18, if window.stays() { 9 } else { 12 }));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            match window {
                Window::Tracker => self.tracker(ui),
                Window::Guide => self.guide(ui),
                Window::Labels => {}
                _ => {
                    self.strip(ui, window);
                    ui.add_space(if window == Window::Price { 2.0 } else { 8.0 });
                    self.page(ui, Tab::of(window), Some(window));
                }
            }
            theme::window_frame(ui, ui.clip_rect());
        });
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) {
        const MENU: f32 = 210.0;
        let frame = Frame::new().fill(theme::BACKGROUND);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let window = ui.max_rect();
            theme::surround(ui, window);
            self.dashboard_bar(ui, window);
            let area = window.with_min_y(window.top() + BAR);
            let (menu, page) = area.split_left_right_at_x(area.left() + MENU);
            theme::page(ui, page);
            theme::page_edge(ui, page.left_top(), page.right_top());
            theme::page_edge(ui, page.left_top(), page.left_bottom());
            let menu = menu.with_min_x(menu.left() + 18.0).shrink2(vec2(0.0, 18.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(menu), |ui| {
                self.league_choice(ui);
                ui.add_space(14.0);
                for (tab, label) in pages() {
                    if theme::menu_item(ui, self.tab == tab, label) {
                        self.tab = tab;
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    if theme::key(ui, "Quit").clicked() {
                        self.quitting = true;
                        ui.ctx().request_repaint();
                    }
                    ui.set_max_width(MENU - 34.0);
                    ui.colored_label(
                        theme::MUTED,
                        "Closing this window keeps the app in the system tray, ready for the game. Click its icon next to the clock to bring it back.",
                    );
                });
            });
            let mut page = page.shrink2(vec2(28.0, 18.0));
            // Longer rows are hard to follow across.
            page.set_width(page.width().min(860.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
                self.page(ui, self.tab, None);
            });
            theme::window_frame(ui, window);
            resize_edges(ui, window);
        });
    }

    /// Takes the place of Windows' own title bar.
    fn dashboard_bar(&mut self, ui: &mut egui::Ui, window: egui::Rect) {
        let bar = window.with_max_y(window.top() + BAR);
        let handle = ui.interact(bar, ui.scope_id().with("bar"), egui::Sense::click_and_drag());
        if handle.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if handle.double_clicked() {
            let full = ui.input(|input| input.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!full));
        }
        let inside = bar.shrink2(vec2(26.0, 8.0));
        let layout = Layout::left_to_right(Align::Center);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inside).layout(layout), |ui| {
            let name = theme::heading(overlay::TITLE, 22.0).color(theme::TEXT);
            ui.add(egui::Label::new(name).selectable(false));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::close(ui)
                    .on_hover_text("Close; the app stays in the system tray")
                    .clicked()
                {
                    self.hotkeys.show_dashboard(false);
                }
                if theme::key(ui, "–").on_hover_text("Minimise").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            });
        });
    }
}

/// Lets the dashboard be resized by its right and bottom edges, which have no Windows border.
fn resize_edges(ui: &egui::Ui, window: egui::Rect) {
    use egui::{CursorIcon, ResizeDirection};
    const GRIP: f32 = 8.0;
    let right = window.with_min_x(window.right() - GRIP);
    let bottom = window.with_min_y(window.bottom() - GRIP);
    let corner = egui::Rect::from_min_max(window.max - vec2(20.0, 20.0), window.max);
    for (name, area, direction, icon) in [
        ("right", right, ResizeDirection::East, CursorIcon::ResizeHorizontal),
        ("bottom", bottom, ResizeDirection::South, CursorIcon::ResizeVertical),
        ("corner", corner, ResizeDirection::SouthEast, CursorIcon::ResizeNwSe),
    ] {
        let edge = ui.interact(area, ui.scope_id().with(name), egui::Sense::drag());
        if edge.on_hover_cursor(icon).drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

/// The app as each of its windows sees it. All of them run on the same thread.
#[derive(Clone)]
struct Shared(Arc<Mutex<App>>);

impl Shared {
    fn app(&self) -> MutexGuard<'_, App> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn viewport(window: Window) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(window.title())
}

/// Windows that are hidden draw themselves once they are shown.
fn repaint_open(ctx: &egui::Context, app: &App, after: Duration) {
    for window in Window::ALL.into_iter().filter(|window| app.hotkeys.is_open(*window)) {
        ctx.request_repaint_after_for(after, viewport(window));
    }
}

impl eframe::App for Shared {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let mut app = self.app();
        let mut news = false;
        while let Ok(event) = app.events.try_recv() {
            app.handle(event);
            news = true;
        }
        if news {
            repaint_open(ctx, &app, Duration::ZERO);
        }
        if app.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            app.hotkeys.show_dashboard(false);
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.app().store_session();
        tray::remove();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        for window in Window::used() {
            let (width, height) = window.size();
            let builder = egui::ViewportBuilder::default()
                .with_title(window.title())
                .with_inner_size([width, height])
                .with_decorations(false)
                .with_resizable(false)
                .with_taskbar(false)
                .with_always_on_top()
                .with_active(false)
                // The hotkey thread shows it, without taking focus from the game.
                .with_visible(false);
            let shared = self.clone();
            ui.ctx().show_viewport_deferred(viewport(window), builder, move |ui, _| {
                let mut app = shared.app();
                app.window(ui, window);
                after_click(ui, &app);
            });
        }
        let mut app = self.app();
        if !app.attached {
            // The windows exist from the second frame on, and so does this one on screen.
            app.attached = app.hotkeys.attach();
            if app.attached && app.start_hidden {
                app.hotkeys.show_dashboard(false);
            }
            ui.ctx().request_repaint();
        }
        let size = app.settings.size;
        if ui.ctx().zoom_factor() != size {
            ui.ctx().set_zoom_factor(size);
        }
        app.dashboard(ui);
        after_click(ui, &app);
    }
}

/// A click in one window can change what the others show.
fn after_click(ui: &egui::Ui, app: &App) {
    if ui.input(|input| input.pointer.any_released()) {
        // By then the hotkey thread has opened or closed what was clicked.
        let after = Duration::from_millis(50);
        repaint_open(ui.ctx(), app, after);
        ui.ctx().request_repaint_after_for(after, egui::ViewportId::ROOT);
    }
}

/// The controller shortcuts. Returns whether the user changed them.
fn pad_choice(ui: &mut egui::Ui, pad: &mut Pad, controller: Option<Controller>) -> bool {
    let before = *pad;
    let menu = |ui: &mut egui::Ui, id: &str, button: &mut u16| {
        let used = [before.hold, before.check, before.read, before.close];
        let look = controller.unwrap_or(Controller::Xbox);
        ui.horizontal(|ui| {
            theme::button_icon(ui, *button, look);
            let name = settings::button_name(*button, controller);
            // Less at the largest text size, where three of them must fit side by side.
            let width = ui.available_width().min(140.0);
            let menu = egui::ComboBox::from_id_salt(("pad", id)).width(width).selected_text(name);
            let menu = menu.truncate();
            let menu = menu.show_ui(ui, |ui| {
                for (other, _) in settings::BUTTONS {
                    if other == 0 || other == *button || !used.contains(&other) {
                        ui.horizontal(|ui| {
                            theme::button_icon(ui, other, look);
                            let name = settings::button_name(other, controller);
                            ui.selectable_value(button, other, name);
                        });
                    }
                }
            });
            theme::polish(ui, &menu.response);
        });
    };
    ui.label("Controller button to hold for the shortcuts below");
    menu(ui, "hold", &mut pad.hold);
    if pad.hold != 0 {
        ui.columns(3, |columns| {
            for (ui, (label, button)) in columns.iter_mut().zip([
                ("Price the item", &mut pad.check),
                ("Read the screen", &mut pad.read),
                ("Close windows", &mut pad.close),
            ]) {
                ui.label(label);
                menu(ui, label, button);
            }
        });
        ui.colored_label(
            theme::MUTED,
            "Hold it and move the right stick to scroll. In this dashboard, the D-pad changes the page, the right stick scrolls and B or Circle closes. The game notices these buttons too, so pick ones that do no harm there.",
        );
    }
    *pad != before
}

/// Two menus, for the modifier keys and the key. A choice that `other` already has is ignored.
fn hotkey_choice(
    ui: &mut egui::Ui,
    id: &str,
    hotkey: &mut Hotkey,
    other: Hotkey,
    allowed: impl Fn(u32) -> bool,
) {
    let mut choice = *hotkey;
    ui.horizontal(|ui| {
        let name = |modifiers: u32| {
            let found = settings::MODIFIERS.iter().find(|(m, _)| *m == modifiers);
            found.map_or("", |m| m.1).trim_end_matches('+')
        };
        let shown = |modifiers| if modifiers == 0 { "No modifier" } else { name(modifiers) };
        let menu = egui::ComboBox::from_id_salt((id, "modifiers"))
            .selected_text(shown(choice.modifiers))
            .show_ui(ui, |ui| {
                for (modifiers, _) in settings::MODIFIERS.into_iter().filter(|m| allowed(m.0)) {
                    ui.selectable_value(&mut choice.modifiers, modifiers, shown(modifiers));
                }
            });
        theme::polish(ui, &menu.response);
        if !settings::keys(choice.modifiers).any(|key| key == choice.key) {
            // Going to no modifier needs a function key.
            choice.key = settings::keys(choice.modifiers)
                .find(|&key| Hotkey { key, ..choice } != other)
                .unwrap_or(choice.key);
        }
        let menu = egui::ComboBox::from_id_salt((id, "key"))
            .selected_text(settings::key_name(choice.key))
            .show_ui(ui, |ui| {
                for key in settings::keys(choice.modifiers) {
                    ui.selectable_value(&mut choice.key, key, settings::key_name(key));
                }
            });
        theme::polish(ui, &menu.response);
    });
    if choice != other {
        *hotkey = choice;
    }
}

/// The item as the game shows it. Clicking a mod adds it to the search or takes it out.
fn sold_on_exchange(item: &Item) -> bool {
    item.category.is_none() && item.name.is_empty()
}

fn item_details(
    ui: &mut egui::Ui,
    item: &mut Item,
    tolerance: &mut f64,
    deadly: &mut BTreeSet<String>,
) {
    let waystone = item.is_waystone();
    let sides = if waystone || item.mods.iter().any(|m| m.tier.is_some()) { 56.0 } else { 0.0 };
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let danger = item.mods.iter().filter(|m| deadly.contains(&item::wording(&m.text))).count();
        if waystone && danger > 0 {
            let plural = if danger == 1 { "" } else { "s" };
            ui.label(theme::bold(format!("{danger} deadly mod{plural}"), 18.0).color(theme::ERROR));
        }
        let facts = [
            ("Rarity", Some(item.rarity.clone())),
            ("Item level", item.item_level.map(|level| level.to_string())),
            ("Quality", item.quality.filter(|q| *q > 20).map(|q| format!("{q}%"))),
            ("Level", item.gem_level.map(|level| level.to_string())),
            ("Stack size", item.stack.map(|stack| stack.to_string())),
        ];
        let facts: Vec<_> = facts
            .into_iter()
            .filter_map(|(label, value)| Some(format!("{label} {}", value?)))
            .collect();
        ui.colored_label(theme::MUTED, facts.join("    "));
        for total in &mut item.totals {
            let unit = if total.id.starts_with("map_") { "%" } else { "" };
            let text = format!("{}: {:.0}{unit}", total.label, total.value);
            let response = ui.add(egui::Button::selectable(total.selected, text));
            if total.selected {
                theme::polish(ui, &response);
            }
            if response.clicked() {
                total.selected = !total.selected;
            }
        }
        if !item.mods.is_empty() {
            theme::divider(ui);
        }
        for m in &mut item.mods {
            let searchable = !m.ids.is_empty();
            let wording = item::wording(&m.text);
            let marked = waystone && deadly.contains(&wording);
            let color = match searchable {
                _ if marked => theme::ERROR,
                true => theme::MOD,
                false => theme::MUTED,
            };
            let text = RichText::new(&m.text).color(color).size(14.0);
            let button = egui::Button::selectable(m.selected, text).wrap();
            let response = ui
                .scope(|ui| {
                    // Leaves room for the tier on the left, and the same on the right.
                    ui.set_max_width(ui.available_width() - sides);
                    ui.spacing_mut().button_padding = vec2(6.0, 1.0);
                    ui.add_enabled(searchable, button)
                })
                .inner
                .on_disabled_hover_text("The trade site cannot search for this");
            if m.selected {
                theme::polish(ui, &response);
            }
            if response.clicked() {
                m.selected = !m.selected;
            }
            if waystone {
                let center = egui::pos2(ui.max_rect().right() - 12.0, response.rect.center().y);
                let place = egui::Rect::from_center_size(center, vec2(24.0, 24.0));
                let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(place));
                if theme::gem_toggle(ui, marked, "") {
                    if marked {
                        deadly.remove(&wording);
                    } else {
                        deadly.insert(wording);
                    }
                }
            }
            if let Some(tier) = &m.tier {
                let color = if tier.starts_with('P') { theme::PREFIX } else { theme::SUFFIX };
                tier_label(ui, response.rect.center().y, tier, color);
            }
        }
    });
    if waystone && !item.mods.is_empty() {
        ui.colored_label(theme::MUTED, "Click a gem to mark that mod as deadly for you.");
    }
    if !item.totals.is_empty() || item.mods.iter().any(|m| m.value.is_some()) {
        theme::divider(ui);
        ui.horizontal(|ui| {
            for (share, label) in ROLLS {
                if theme::gem_toggle(ui, *tolerance == share, label) {
                    *tolerance = share;
                }
            }
        });
    }
    if item.category.is_some()
        && item.rarity != "Unique"
        && theme::gem_toggle(ui, item.exact_base, &format!("Only {}", item.base))
    {
        item.exact_base = !item.exact_base;
    }
}

fn tier_label(ui: &egui::Ui, y: f32, tier: &str, color: Color32) {
    let at = egui::pos2(ui.max_rect().left(), y);
    let font = egui::FontId::proportional(13.0);
    ui.painter().text(at, egui::Align2::LEFT_CENTER, tier, font, color);
}

/// Without the name of the character.
fn settings_text(settings: &Settings) -> String {
    let mut text = serde_json::to_value(settings).unwrap_or_default();
    text["character"] = (!settings.character.is_empty()).into();
    text.to_string()
}

fn log_start(cc: &eframe::CreationContext<'_>, settings: &Settings) {
    use eframe::glow::{self, HasContext};
    if let Some(gl) = &cc.gl {
        // SAFETY: the context is current while the app is created.
        let [maker, card, version] = [glow::VENDOR, glow::RENDERER, glow::VERSION]
            .map(|what| unsafe { gl.get_parameter_string(what) });
        log!("graphics: {maker}, {card}, OpenGL {version}");
    }
    log!("settings: {}", settings_text(settings));
}

fn log_event(event: &Event) {
    use overlay::Event as Overlay;
    let failed = |error: &anyhow::Error| format!("failed: {error:#}");
    log!(
        "{}",
        match event {
            Event::Loaded(Ok((leagues, _))) => format!("trade data loaded, leagues {leagues:?}"),
            Event::Loaded(Err(e)) => format!("trade data {}", failed(e)),
            Event::Found(number, Ok(Answer::Exchange(quote))) =>
                format!("search {number}: exchange {quote:?}"),
            Event::Found(number, Ok(Answer::Listings(found))) => {
                let prices: Vec<_> = found.listings.iter().map(|l| l.price.as_str()).collect();
                format!("search {number}: {} listings, {prices:?}", found.total)
            }
            Event::Found(number, Err(e)) => format!("search {number} {}", failed(e)),
            Event::Read(r) => format!(
                "read: gold {:?}, XP {:?}, stash {:?}, error {:?}",
                r.gold,
                r.xp,
                r.stash,
                r.error.as_ref().map(|e| format!("{e:#}"))
            ),
            Event::Ritual(number, Ok(items)) => format!("ritual window {number}: {items:?}"),
            Event::Named(number, name, count) =>
                format!("item under the mouse {number}: {name}, stack {count:?}"),
            Event::Ritual(number, Err(e)) => format!("ritual window {number} {}", failed(e)),
            Event::Tracked { gold, xp, .. } => format!("tracked: gold {gold:?}, XP {xp:?}"),
            Event::Castles(_, Ok(castles)) =>
                format!("castles: {:?}", castles.as_ref().map(Vec::len)),
            Event::Castles(_, Err(e)) => format!("castles {}", failed(e)),
            Event::Prices(_, Ok(prices)) => format!("market: {} prices", prices.by_name.len()),
            Event::Prices(_, Err(e)) => format!("market {}", failed(e)),
            Event::Update(Ok(newest)) => format!("newest version: {newest:?}"),
            Event::Update(Err(e)) => format!("looking for an update {}", failed(e)),
            Event::Tray(choice) => format!("tray: {choice:?}"),
            Event::Overlay(event) => match event {
                Overlay::Game(log) =>
                    format!("game found, its log {} exists: {}", log.display(), log.exists()),
                Overlay::Closed => "game closed".to_owned(),
                Overlay::Idle => "idle".to_owned(),
                // Anything else on the clipboard is private.
                Overlay::Copied(text) if text.contains("Rarity: ") => format!("copied:\n{text}"),
                Overlay::Copied(text) =>
                    format!("copied no item, but {} characters", text.chars().count()),
                Overlay::Pictured(Ok(picture))
                | Overlay::Nothing(Ok(picture), _)
                | Overlay::Inventory(Ok(picture)) =>
                    format!("picture of {}x{}", picture.width, picture.height),
                Overlay::Pictured(Err(e))
                | Overlay::Nothing(Err(e), _)
                | Overlay::Inventory(Err(e)) => format!("picture {}", failed(e)),
                Overlay::Controller(controller) => format!("controller: {controller:?}"),
                Overlay::Taken(hotkey) => format!("another app has {}", hotkey.label()),
                // Too many to be of use.
                Overlay::Scroll { .. } | Overlay::Page { .. } | Overlay::Zone { .. } => return,
            },
        }
    );
}

/// Compares by number: 0.10.0 is newer than 0.9.0.
fn is_newer(version: &str, than: &str) -> bool {
    let numbers = |version: &str| -> Vec<u32> {
        version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
    };
    numbers(version) > numbers(than)
}

/// Waits for the next request that is still of use. `None` once the app is gone.
fn next_request(waiting: &mut VecDeque<Request>, requests: &Receiver<Request>) -> Option<Request> {
    let search = |request: &Request| matches!(request, Request::Search { .. });
    loop {
        let request = waiting.pop_front().or_else(|| requests.recv().ok())?;
        waiting.extend(requests.try_iter());
        // The answer to an older search would be dropped, and each one counts towards the site's limit.
        if !search(&request) || !waiting.iter().any(search) {
            return Some(request);
        }
    }
}

/// Prefers the exchange price: listed currency prices are often bait.
fn answer(
    client: &mut trade::Client,
    league: &str,
    query: &serde_json::Value,
    unique: bool,
    exchange: Option<String>,
) -> anyhow::Result<Answer> {
    if let Some(name) = exchange {
        // Without poe.ninja, listings are still better than nothing.
        if let Ok(prices) = client.exchange_prices(league)
            && let Some(price) = prices.get(&name)
        {
            return Ok(Answer::Exchange(*price));
        }
    }
    client.search(league, query, unique).map(Answer::Listings)
}

/// Gold, if the inventory is open, and XP.
fn read_inventory(picture: &Picture) -> (Option<u64>, Option<f64>) {
    let words = picture.words().unwrap_or_else(|error| {
        log!("text recognition failed: {error:#}");
        Vec::new()
    });
    let open = scan::inventory_open(picture, &words);
    log!("text recognition: {} words, inventory open: {open}", words.len());
    (open.then(|| scan::gold(picture, &words)).flatten(), scan::xp(picture))
}

/// Reads and prices everything recognised in one picture. Takes about a third of a second.
fn read_picture(
    client: &mut trade::Client,
    league: String,
    taken: Instant,
    picture: &Picture,
) -> Reading {
    let (words, mut error) = match picture.words() {
        Ok(words) => (words, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    log!("text recognition: {} words", words.len());
    let (gold, xp) = (scan::gold(picture, &words), scan::xp(picture));
    let mut stash = None;
    // Without prices, saving a tab would record it as worthless.
    let mut read_items = || -> anyhow::Result<()> {
        if stash::ON {
            // Only a cross-check for stash tabs, so they can be read without.
            let icons = client.icons();
            let icons = icons.as_ref().map_or(&[][..], |i| i);
            if let Some((name, counts)) = scan::stash(picture, icons) {
                stash = Some((name, priced(client, &league, counts)?));
            }
        }
        Ok(())
    };
    if let Err(e) = read_items() {
        error = Some(e);
    }
    Reading { league, taken, gold, xp, stash, error }
}

/// Prices everything recognised in an open ritual window. `None` if there is none.
fn read_ritual(
    client: &mut trade::Client,
    league: &str,
    picture: &Picture,
    words: &[Word],
) -> anyhow::Result<Option<Ritual>> {
    let open = scan::ritual_title(words, picture.height).is_some();
    log!("text recognition: {} words, ritual window: {open}", words.len());
    if !open {
        return read_rewards(client, league, words);
    }
    // Omens and currency can do without them.
    let (uniques, prices) = match client.uniques(league) {
        Ok(uniques) => (uniques.icons.clone(), uniques.by_name.clone()),
        Err(error) => {
            log!("no uniques: {error:#}");
            Default::default()
        }
    };
    let Some(found) = scan::ritual(picture, words, client.icons()?, &uniques) else {
        return Ok(None);
    };
    let (grid, unknown) = (found.grid, found.unknown);
    let items: Vec<_> = found
        .items
        .into_iter()
        .map(|item| {
            // Tiers of one currency look the same here, so this names the lowest.
            let names: Vec<_> = item.icons.iter().map(|icon| icon.names[0].clone()).collect();
            (names, item.count, item.icons[0].names.len() > 1, item.at, item.size)
        })
        .collect();
    let mut goods = Vec::new();
    for (names, count, tiers, at, size) in items {
        let mut stacks = priced(client, league, names.into_iter().map(|name| (name, count)))?;
        for stack in &mut stacks {
            if let Some(unique) = prices.get(&stack.name) {
                stack.price = Some(*unique);
            }
        }
        stacks.sort_by(|a, b| b.value().divine.total_cmp(&a.value().divine));
        let stack = stacks.remove(0);
        goods.push(Good { stack, others: stacks, dearer: tiers, at, size, copied: None });
    }
    Ok(Some(Ritual { grid, goods, unknown }))
}

/// What there is to price when the game copied nothing.
fn read_offers(
    client: &mut trade::Client,
    number: u64,
    league: &str,
    picture: &Picture,
    mouse: (f32, f32),
) -> anyhow::Result<Event> {
    let words = picture.words()?;
    let ritual = read_ritual(client, league, picture, &words)?;
    if ritual.is_none() {
        let known = client.exchange_names(league)?;
        let known = known.iter().map(String::as_str);
        if let Some((name, count)) = scan::hovered(&words, known, mouse, picture.height, |line| {
            scan::larger_stack_size(picture, line)
        }) {
            return Ok(Event::Named(number, name, count));
        }
    }
    Ok(Event::Ritual(number, Ok(ritual)))
}

/// Prices what an expedition gives for its runes. It has no squares to put the prices on.
fn read_rewards(
    client: &mut trade::Client,
    league: &str,
    words: &[Word],
) -> anyhow::Result<Option<Ritual>> {
    let known = client.exchange_prices(league)?.keys().map(String::as_str);
    let rewards = scan::rewards(words, known);
    log!("expedition: {} rewards", rewards.len());
    if rewards.is_empty() {
        return Ok(None);
    }
    let good = |(row, stack)| Good {
        stack,
        others: Vec::new(),
        dearer: false,
        at: (0, row),
        size: (1, 1),
        copied: None,
    };
    let goods = priced(client, league, rewards)?.into_iter().enumerate().map(good).collect();
    Ok(Some(Ritual { goods, ..Default::default() }))
}

/// What the price window lists, or says instead.
fn ritual_or_notice(found: anyhow::Result<Option<Ritual>>) -> Result<Ritual, String> {
    found.map_err(|error| format!("{error:#}"))?.ok_or_else(|| NOTHING_TO_PRICE.to_owned())
}

fn priced(
    client: &mut trade::Client,
    league: &str,
    counts: impl IntoIterator<Item = (String, u32)>,
) -> anyhow::Result<Vec<Stack>> {
    let prices = client.exchange_prices(league)?;
    let stack = |(name, count)| {
        let quote = prices.get(&name);
        Stack { price: quote.map(|q| q.price), trend: quote.and_then(|q| q.trend()), name, count }
    };
    Ok(counts.into_iter().map(stack).collect())
}

/// Totals of the last days, and a bar for each day's time in maps.
fn recent_days(ui: &mut egui::Ui, sessions: &[&Summary]) {
    let (now, offset) = local_time();
    let days = session::by_day(sessions.iter().copied(), now, offset);
    let maps: usize = days.iter().map(|day| day.maps).sum();
    let seconds: u64 = days.iter().map(|day| day.map_seconds).sum();
    let profits: Vec<f64> = days.iter().filter_map(|day| day.profit).collect();
    let average = seconds.checked_div(maps as u64).map(|s| clock(Duration::from_secs(s)));
    let profit = (!profits.is_empty()).then(|| divine_change(profits.iter().sum()));
    ui.label(format!("Last {} days", session::DAYS));
    let totals = [
        (Some(hours(seconds)), "Time in maps"),
        (Some(maps.to_string()), "Maps"),
        (average, "Average per map"),
        (profit, "Profit"),
    ];
    let totals = with_profit(&totals);
    ui.columns(totals.len(), |columns| {
        for (ui, (value, label)) in columns.iter_mut().zip(totals) {
            ui.vertical_centered(|ui| {
                theme::figure(ui, value.as_deref().unwrap_or("-"));
                ui.colored_label(theme::MUTED, *label);
            });
        }
    });
    ui.add_space(6.0);
    ui.label("Time in maps per day");
    let today = session::day(now, offset);
    let bars: Vec<_> = days
        .iter()
        .zip(today + 1 - session::DAYS as i64..)
        .map(|(day, date)| {
            // Day 0 was a Thursday.
            const NAMES: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
            let name = if date == today { "Today" } else { NAMES[date.rem_euclid(7) as usize] };
            let plural = if day.maps == 1 { "" } else { "s" };
            let mut details = format!("{} in {} map{plural}", hours(day.map_seconds), day.maps);
            if stash::ON
                && let Some(profit) = day.profit
            {
                details += &format!("\n{} profit", divine_change(profit));
            }
            theme::Bar {
                name,
                value: day.map_seconds as f32,
                label: hours(day.map_seconds),
                details,
            }
        })
        .collect();
    theme::bars(ui, &bars);
}

/// One row per stack, most valuable first.
fn stack_rows<'a>(ui: &mut egui::Ui, stacks: impl IntoIterator<Item = &'a Stack>) {
    let mut stacks: Vec<_> = stacks.into_iter().collect();
    stacks.sort_by(|a, b| b.value().divine.total_cmp(&a.value().divine));
    theme::row_header(ui, &[(0.0, "Item"), (0.63, "Value"), (0.83, "7 d")]);
    for stack in stacks {
        let value = match stack.price {
            Some(_) => theme::bold(short_price(stack.value()), 15.0),
            None => RichText::new("No price").color(theme::MUTED),
        };
        let name = match stack.count {
            1 => stack.name.clone(),
            count => format!("{}x {}", thousands(count.into()), stack.name),
        };
        let trend = stack.trend.map_or("-".into(), |trend| {
            RichText::new(format!("{trend:+.0}%")).color(trend_color(trend))
        });
        let row = theme::row(ui, &[(0.0, name.into()), (0.63, value), (0.83, trend)]);
        let click = ui.interact(row, ui.scope_id().with(&stack.name), egui::Sense::click());
        if click.on_hover_text("Open on the wiki").clicked() {
            overlay::open_url(&trade::wiki_url(&stack.name));
        }
    }
}

fn map_averages(ui: &mut egui::Ui, averages: &maps::Averages) {
    let read = |what: &str, value: Option<(f64, usize)>| match value {
        Some((value, maps)) => {
            let plural = if maps == 1 { "" } else { "s" };
            (compact(value), format!("{what} per map, from {maps} map{plural}"))
        }
        None => ("-".to_owned(), format!("{what} per map, not read yet")),
    };
    let facts = [
        (averages.maps.to_string(), "Maps".to_owned()),
        (format!("{:.2}", averages.per_hour), "Maps per hour".to_owned()),
        (clock(Duration::from_secs(averages.seconds)), "Average time".to_owned()),
        (averages.deaths.map_or("-".to_owned(), |deaths| deaths.to_string()), "Deaths".to_owned()),
        read("XP", averages.xp),
        read("Gold", averages.gold),
    ];
    for facts in facts.chunks(3) {
        ui.columns(3, |columns| {
            for (ui, (value, label)) in columns.iter_mut().zip(facts) {
                ui.vertical_centered(|ui| {
                    ui.label(theme::bold(value, 22.0));
                    ui.colored_label(theme::MUTED, label);
                });
            }
        });
    }
}

/// Draws an item's picture in the middle of `area`, once it is loaded.
fn item_picture(
    ui: &egui::Ui,
    area: egui::Rect,
    pictures: &mut Pictures,
    addresses: &HashMap<String, String>,
    name: &str,
) {
    let Some(picture) = addresses.get(name).and_then(|at| pictures.get(ui.ctx(), at)) else {
        return;
    };
    let size = picture.resolution_vec2();
    let size = size * (area.size() / size).min_elem();
    let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let place = egui::Rect::from_center_size(area.center(), size);
    ui.painter().image(picture.id(), place, whole, Color32::WHITE);
}

/// Items with a gem that is set for favourites. Returns the name of the item whose gem was clicked.
fn market_rows(
    ui: &mut egui::Ui,
    list: &str,
    rows: &[(&str, Option<Quote>)],
    favourites: &BTreeSet<String>,
    pictures: &mut Pictures,
    market: &Market,
) -> Option<String> {
    const GEM: f32 = 30.0;
    const PICTURE: f32 = 24.0;
    let name_at = (GEM + PICTURE) / ui.available_width();
    // Room for more than a half of the page has.
    let wide = ui.available_width() > 520.0;
    let [price_at, trend_at] = if wide { [0.44, 0.74] } else { [0.6, 0.82] };
    const TRADED: f32 = 0.6;
    const LINE: f32 = 0.84;
    let mut header = vec![(name_at, "Item"), (price_at, "Price"), (trend_at, "7 days")];
    if wide {
        header.insert(2, (TRADED, "Traded"));
    }
    theme::row_header(ui, &header);
    let mut clicked = None;
    for &(name, quote) in rows {
        let price = match quote {
            Some(quote) => theme::bold(short_price(quote.price), 15.0),
            None => RichText::new("No price").color(theme::MUTED),
        };
        let trend = quote.and_then(|quote| quote.trend());
        let change = trend.map_or("-".into(), |trend| {
            RichText::new(format!("{trend:+.0}%")).color(trend_color(trend))
        });
        let mut columns = vec![(name_at, name.into()), (price_at, price), (trend_at, change)];
        if wide {
            let traded = quote.map_or("-".to_owned(), |quote| {
                format!("{} div", compact(quote.traded).trim_start_matches('+'))
            });
            columns.insert(2, (TRADED, traded.into()));
        }
        let row = theme::row(ui, &columns);
        if !ui.is_rect_visible(row) {
            continue;
        }
        let (gem, rest) = row.split_left_right_at_x(row.left() + GEM);
        let click = ui.interact(rest, ui.scope_id().with((list, name)), egui::Sense::click());
        let picture = rest.with_max_x(rest.left() + PICTURE).shrink2(vec2(0.0, 1.0));
        item_picture(ui, picture, pictures, &market.pictures, name);
        // The name may be cut off in the row.
        let mut hover = name.to_owned();
        if let (Some(days), Some(trend)) = (quote.and_then(|quote| quote.history), trend) {
            if wide {
                let area = row.with_min_x(row.left() + row.width() * LINE).shrink2(vec2(10.0, 5.0));
                // It starts at the price of 7 days ago.
                let values: Vec<_> = [0.0].into_iter().chain(days).collect();
                theme::sparkline(ui, area, &values, trend_color(trend));
            }
            let days = days.map(|day| format!("{day:+.0}%")).join("  ");
            hover += &format!("\nAgainst the divine orb, after each of the last 7 days:\n{days}");
        }
        hover += "\nOpen on the wiki";
        if click.on_hover_text(hover).clicked() {
            overlay::open_url(&trade::wiki_url(name));
        }
        let gem = gem.with_min_x(gem.left() + 6.0);
        // Not a scope, which would move the rows below.
        let mut gem = ui.new_child(egui::UiBuilder::new().id_salt((list, name)).max_rect(gem));
        if theme::gem_toggle(&mut gem, favourites.contains(name), "") {
            clicked = Some(name.to_owned());
        }
    }
    clicked
}

fn gains(ui: &mut egui::Ui, session: &Session, maps: usize, read: &str) {
    let profit = session.profit();
    if session.xp.is_none() && session.gold.is_none() && profit.is_none() {
        ui.label(if stash::ON {
            format!("Press {read} now and again later to measure XP, gold and profit. Open your inventory for gold, and your stash tabs for profit.")
        } else {
            format!("Press {read} now and again later to measure XP and gold. Open your inventory for gold.")
        });
        return;
    }
    theme::row_header(ui, &[(0.0, ""), (0.16, "Gained"), (0.44, "Per hour"), (0.74, "Per map")]);
    let row =
        |ui: &mut egui::Ui, label: &str, total: f64, rate: Option<f64>, text: fn(f64) -> String| {
            let rate = rate.map_or("Read later".into(), |rate| theme::bold(text(rate), 15.0));
            let per_map = if maps > 0 { text(total / maps as f64) } else { "-".to_owned() };
            theme::row(
                ui,
                &[
                    (0.0, label.into()),
                    (0.16, text(total).into()),
                    (0.44, rate),
                    (0.74, per_map.into()),
                ],
            );
        };
    let mut gain = |label, gain: Option<Gain>, text| {
        if let Some(gain) = gain {
            row(ui, label, gain.total(), gain.per_hour(), text);
        }
    };
    gain("XP", session.xp, xp_change);
    gain("Gold", session.gold, signed);
    if let Some(profit) = profit {
        let time = session.started.elapsed();
        let rate = (time >= session::MIN_GAP).then(|| profit / time.as_secs_f64() * 3600.0);
        row(ui, "Stash", profit, rate, divine_change);
    }
}

/// Turns reading by itself on and off, and says what it does. GGG wants the player to know.
fn track_choice(ui: &mut egui::Ui, settings: &mut Settings) -> bool {
    let before = (settings.track, settings.inventory);
    if theme::gem_toggle(ui, settings.track, "Track gold and XP of each map by itself") {
        settings.track = !settings.track;
    }
    if settings.track {
        ui.horizontal(|ui| {
            ui.label("My key for the inventory in the game");
            let menu = egui::ComboBox::from_id_salt("inventory")
                .width(60.0)
                .selected_text(settings::key_name(settings.inventory))
                .show_ui(ui, |ui| {
                    for key in settings::keys(settings::MODIFIERS[0].0) {
                        ui.selectable_value(&mut settings.inventory, key, settings::key_name(key));
                    }
                });
            theme::polish(ui, &menu.response);
        });
    }
    let key = settings::key_name(settings.inventory);
    ui.colored_label(
        theme::MUTED,
        format!("Each time you press {key} in the game, the app takes one picture, reads your gold and XP from it, and throws it away. Open your inventory once per map, before you leave it, for exact numbers."),
    );
    before != (settings.track, settings.inventory)
}

/// Scrolls this many points down.
fn scroll_by(ui: &egui::Ui, by: f32) {
    if by != 0.0 {
        ui.scroll_with_delta_animation(vec2(0.0, -by), egui::style::ScrollAnimation::none());
    }
}

fn guide_steps(ui: &mut egui::Ui, stop: &guide::Stop) {
    let line = |ui: &mut egui::Ui, parts: &[(&str, Color32)]| {
        let mut job = egui::text::LayoutJob::default();
        for (text, color) in parts {
            for (i, part) in text.split('*').enumerate() {
                let text = if i % 2 == 0 { RichText::new(part) } else { theme::bold(part, 16.0) };
                let font = egui::FontSelection::Default;
                text.color(*color).append_to(&mut job, ui.style(), font, Align::Center);
            }
        }
        ui.horizontal_top(|ui| {
            ui.colored_label(theme::GOLD_LIT, "•");
            ui.add(egui::Label::new(job).wrap());
        });
    };
    for step in &stop.steps {
        // Spaces alone would wrap onto a line of their own.
        let gap = if step.reward.is_empty() { "" } else { "  " };
        let reward = format!("{gap}{}", step.reward);
        let optional = if step.optional { "Optional: " } else { "" };
        line(
            ui,
            &[(optional, theme::MUTED), (&step.text, theme::TEXT), (&reward, theme::GOLD_LIT)],
        );
    }
    if !stop.tips.is_empty() {
        theme::divider(ui);
    }
    for tip in &stop.tips {
        match tip.strip_prefix("! ") {
            Some(warning) => line(ui, &[(warning, theme::ERROR)]),
            None => line(ui, &[(tip, theme::MUTED)]),
        }
    }
}

/// Weakest first.
fn castle_rows(ui: &mut egui::Ui, mut castles: Vec<&Castle>) {
    castles.sort_by(|a, b| a.relative_strength.total_cmp(&b.relative_strength));
    theme::row_header(
        ui,
        &[(0.0, "Held by"), (0.38, "Faction"), (0.6, "Strength"), (0.78, "Since")],
    );
    for castle in castles {
        let since = castle.captured.as_deref().and_then(|time| time.get(..10));
        theme::row(
            ui,
            &[
                (0.0, castle.account.as_deref().unwrap_or("-").into()),
                (0.38, castle.faction().into()),
                (0.6, format!("{:.0}%", castle.relative_strength * 100.0).into()),
                (0.78, since.unwrap_or("-").into()),
            ],
        );
    }
}

/// How much of full XP an area gives, as text, and its colour.
fn xp_share(level: u32, area: u32) -> (String, Color32) {
    let (low, high) = session::xp_share(level, area);
    let (low, high) = ((low * 100.0).round(), (high * 100.0).round());
    let share = if low == high { format!("{low}%") } else { format!("{low}% to {high}%") };
    (share, if low >= 100.0 { theme::GOOD } else { theme::TEXT })
}

/// Returns whether the user changed their character or level.
fn xp_penalty(ui: &mut egui::Ui, session: &Session, settings: &mut Settings) -> bool {
    let before = (settings.character.clone(), settings.level);
    ui.horizontal(|ui| {
        if !session.levels.is_empty() {
            let shown = match settings.character.as_str() {
                "" => "Pick your character",
                name => name,
            };
            let menu =
                egui::ComboBox::from_id_salt("character").selected_text(shown).show_ui(ui, |ui| {
                    for (name, level) in &session.levels {
                        if ui.selectable_label(settings.character == *name, name).clicked() {
                            (settings.character, settings.level) = (name.clone(), *level);
                            settings.class = session.classes.get(name).cloned().unwrap_or_default();
                        }
                    }
                });
            theme::polish(ui, &menu.response);
        }
        let shown = match settings.level {
            0 => "Pick your level".to_owned(),
            level => format!("Level {level}"),
        };
        let menu = egui::ComboBox::from_id_salt("level").selected_text(shown).show_ui(ui, |ui| {
            for level in (1..=100).rev() {
                ui.selectable_value(&mut settings.level, level, format!("Level {level}"));
            }
        });
        theme::polish(ui, &menu.response);
    });
    match (settings.level, session.latest(overlay::ticks())) {
        (0, _) => {
            ui.label("Pick your level to see how much XP the area's monsters give you.");
        }
        (_, None) => {
            ui.label("Enter a map to see how much XP its monsters give you.");
        }
        (level, Some((area, ..))) => {
            let (share, color) = xp_share(level, area.level);
            let range = share.contains(" to ");
            ui.horizontal(|ui| {
                ui.label(theme::bold(share, 18.0).color(color));
                ui.label(format!("of full XP in {} (level {})", area.name, area.level));
            });
            if range {
                ui.colored_label(
                    theme::MUTED,
                    "A range, because it is not known whether the first game's extra XP cuts above area level 70 and from character level 95 apply here.",
                );
            }
        }
    }
    before != (settings.character.clone(), settings.level)
}

/// Fits in a table column.
fn short_price(price: ExchangePrice) -> String {
    price_text(price).replace("divine", "div").replace("exalted", "ex")
}

fn trend_color(trend: f64) -> Color32 {
    match trend {
        1.0.. => theme::GOOD,
        ..=-1.0 => theme::ERROR,
        _ => theme::MUTED,
    }
}

/// Levels as a share of the XP bar.
fn xp_change(levels: f64) -> String {
    format!("{:+.1}%", levels * 100.0)
}

/// 35512345.0 becomes "+35.5M".
fn compact(number: f64) -> String {
    let sign = if number < 0.0 { '-' } else { '+' };
    // Just below a limit it would round to "1000.0K".
    match number.abs() {
        size @ 999_950.0.. => format!("{sign}{:.1}M", size / 1e6),
        size @ 999.5.. => format!("{sign}{:.1}K", size / 1e3),
        size => format!("{sign}{size:.0}"),
    }
}

/// With "~" if it is a guess.
fn share(share: Option<session::Share>, text: fn(f64) -> String) -> String {
    share.map_or("-".to_owned(), |share| {
        format!("{}{}", if share.guess { "~" } else { "" }, text(share.amount))
    })
}

fn divine_change(divine: f64) -> String {
    format!("{divine:+.2} div")
}

fn signed(number: f64) -> String {
    format!("{}{}", if number < 0.0 { "-" } else { "+" }, thousands(number.abs()))
}

fn price_text(price: ExchangePrice) -> String {
    let ExchangePrice { divine, exalted } = price;
    if divine >= 1.0 {
        format!("{divine:.2} divine")
    } else if exalted >= 100.0 {
        format!("{exalted:.0} exalted")
    } else if exalted >= 0.01 {
        format!("{exalted:.2} exalted")
    } else {
        "Under 0.01 exalted".to_owned()
    }
}

/// 1234567.0 becomes "1,234,567".
fn thousands(number: f64) -> String {
    let digits = format!("{number:.0}");
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn age(seconds: u64) -> String {
    match seconds {
        0..60 => "Now".to_owned(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86_400),
    }
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Unix time, and how many seconds local time is ahead.
fn local_time() -> (u64, i64) {
    let now = stash::unix_time();
    (now, overlay::local_offset(now))
}

/// As numbered by `session::day`.
fn today() -> i64 {
    let (now, offset) = local_time();
    session::day(now, offset)
}

fn days_ago(days: i64) -> String {
    match days {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ => format!("{days} days ago"),
    }
}

fn hours(seconds: u64) -> String {
    if seconds < 60 * 60 {
        format!("{} min", seconds.div_ceil(60))
    } else {
        format!("{:.1} h", seconds as f64 / 3600.0)
    }
}

fn waiting(ui: &mut egui::Ui, text: &str) {
    // No spinner: an animation would keep the GPU busy while the game needs it.
    ui.colored_label(theme::MUTED, format!("{text}..."));
}

fn window_handle(cc: &eframe::CreationContext<'_>) -> anyhow::Result<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle()?.as_raw() {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get()),
        _ => anyhow::bail!("not a Win32 window"),
    }
}

/// Where the app keeps its files, created if missing.
fn data_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join("poe2-lens");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The default if there is no such file yet.
fn load_json<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    let Some(file) = data_dir().map(|dir| dir.join(name)) else { return T::default() };
    let Ok(text) = std::fs::read(&file) else { return T::default() };
    serde_json::from_slice(&text).unwrap_or_else(|_| {
        // Keeps an unreadable file from being overwritten by the next save.
        let _ = std::fs::rename(&file, file.with_extension("broken.json"));
        T::default()
    })
}

fn save_json(name: &str, value: &impl serde::Serialize) -> anyhow::Result<()> {
    let file = data_dir().context("Windows gave no folder for app data")?.join(name);
    // A crash while writing must not cost the old data.
    let new = file.with_extension("new");
    std::fs::write(&new, serde_json::to_vec(value)?)?;
    std::fs::rename(new, file)?;
    Ok(())
}

fn config(settings: &Settings) -> overlay::Config {
    overlay::Config {
        check: settings.check,
        read: settings.read,
        pad: settings.pad,
        inventory: settings.track.then_some(settings.inventory),
        side: settings.side,
        size: settings.size,
        opacity: settings.opacity,
        tracker: settings.tracker,
        guide: settings.guide,
        dashboard: settings.dashboard,
        second_screen: settings.second_screen,
        places: settings.places,
    }
}

fn league_file() -> Option<PathBuf> {
    Some(data_dir()?.join("league.txt"))
}

/// Failing to save only means picking the league again next time.
fn save_league(league: &str) {
    if let Some(file) = league_file() {
        let _ = std::fs::write(file, league);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_numbers() {
        let texts = [35_512_345.0, 999_960.0, 47_100.0, 999.6, 0.0, -1_600_000.0].map(compact);
        assert_eq!(texts, ["+35.5M", "+1.0M", "+47.1K", "+1.0K", "+0", "-1.6M"]);
    }

    #[test]
    fn puts_prices_on_the_items_of_a_ritual_window() {
        let stack = |name: &str, divine: f64, count| {
            let price = Some(ExchangePrice { divine, exalted: divine * 350.0 });
            Stack { name: name.into(), count, price, trend: None }
        };
        let good = |name, divine, at| Good {
            stack: stack(name, divine, 1),
            others: Vec::new(),
            dearer: false,
            at,
            size: (1, 1),
            copied: None,
        };
        let omen = Good { others: vec![stack("cheap", 0.05, 1)], ..good("dear", 8.5, (1, 2)) };
        assert_eq!(omen.price(), "8.50 div?");
        let named = |name, count| Good { stack: stack(name, 1.0, count), ..good("", 0.0, (0, 0)) };
        assert_eq!(named("Omen of Catalysing Exaltation", 1).short_name(), "Catalysing Exaltation");
        assert_eq!(named("Chaos Orb", 3).short_name(), "3x Chaos Orb");
        assert_eq!(Good { dearer: true, ..good("orb", 0.01, (0, 0)) }.price(), "3.50 ex+");
        assert_eq!(
            Good { stack: stack("orb", 0.01, 3), ..good("", 0.0, (0, 0)) }.price(),
            "10.50 ex"
        );
        let mark = omen.mark(80.0);
        // In the lower right corner of its own square.
        assert_eq!(mark.max, egui::pos2(160.0, 240.0));
        assert!(mark.width() <= 80.0 && mark.height() < 30.0);

        let mut ritual = Ritual { goods: vec![omen], unknown: 3, ..Default::default() };
        let bow = |at| Good { copied: Some("bow".into()), ..good("bow", 2.0, at) };
        // A square without a price gets one, another square of the same item takes it over.
        ritual.add(bow((4, 4)));
        ritual.add(bow((5, 4)));
        assert_eq!((ritual.goods.len(), ritual.unknown), (2, 2));
        assert_eq!(ritual.goods[1].at, (5, 4));
        // A large one keeps its place when it is hovered anywhere.
        ritual.goods.push(Good { size: (2, 4), ..good("shield", 1.0, (8, 0)) });
        ritual.add(good("shield", 1.5, (9, 3)));
        let shield = ritual.goods.pop().unwrap();
        assert_eq!((shield.at, shield.size), ((8, 0), (2, 4)));
        assert_eq!(shield.mark(80.0).max, egui::pos2(800.0, 320.0));
        // What was hovered is certain.
        ritual.add(good("cheap", 0.05, (1, 2)));
        let names: Vec<_> = ritual.goods.iter().map(|good| good.stack.name.as_str()).collect();
        assert_eq!((names, ritual.unknown), (vec!["bow", "cheap"], 2));
    }

    #[test]
    fn says_why_there_are_no_ritual_prices() {
        assert_eq!(ritual_or_notice(Ok(None)).unwrap_err(), NOTHING_TO_PRICE);
        // An open window without anything known is still a ritual window.
        let open = || Ritual { unknown: 2, ..Default::default() };
        assert_eq!(ritual_or_notice(Ok(Some(open()))).unwrap(), open());
        let offline = anyhow::anyhow!("offline").context("Cannot load prices");
        assert_eq!(ritual_or_notice(Err(offline)).unwrap_err(), "Cannot load prices: offline");
    }

    #[test]
    fn compares_versions_by_number() {
        assert!(is_newer("0.10.0", "0.9.9") && is_newer("1.0.0", "0.10.0"));
        assert!(!is_newer("0.5.0", "0.5.0") && !is_newer("0.4.9", "0.5.0"));
    }

    #[test]
    fn runs_only_the_newest_search() {
        let (sender, requests) = channel();
        let search = |number| Request::Search {
            number,
            league: String::new(),
            query: serde_json::Value::Null,
            unique: false,
            exchange: None,
        };
        for request in [search(1), Request::Load, search(2), search(3)] {
            sender.send(request).unwrap();
        }
        drop(sender);
        let mut waiting = VecDeque::new();
        let mut next = || next_request(&mut waiting, &requests);
        assert!(matches!(next(), Some(Request::Load)));
        assert!(matches!(next(), Some(Request::Search { number: 3, .. })));
        assert!(next().is_none());
    }
}
