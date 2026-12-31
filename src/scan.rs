//! Finds the stash tab, the ritual window, gold and XP in one picture of the game.
//! Positions are for the English client; sizes scale with the height of the game window.
use crate::screen::{Picture, Word};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    ops::RangeInclusive,
    sync::LazyLock,
};

/// Slot centres and sizes in a 1440 pixel high game, from saxe78/poe2pricer (see `assets/`).
static TABS: LazyLock<Vec<Tab>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/stash-tabs.json")).expect("bundled file is valid")
});
const LAYOUT_HEIGHT: f32 = 1440.0;
/// Where the stash starts with a mouse and with a controller.
const STASH_OFFSETS: [(f32, f32); 2] = [(0.0, 0.0), (298.0, 55.0)];

static GLYPHS: LazyLock<Vec<Glyph>> = LazyLock::new(|| {
    let mut data = include_bytes!("../assets/digits.bin").as_slice();
    "0123456789K"
        .chars()
        .map(|symbol| {
            let width = usize::from(data[0]);
            let (pixels, rest) = data[1..].split_at(width * GLYPH_HEIGHT);
            data = rest;
            let mut pixels: Vec<f32> = pixels.iter().map(|p| f32::from(*p)).collect();
            normalise(&mut pixels);
            Glyph { symbol, width, pixels }
        })
        .collect()
});
const GLYPH_HEIGHT: usize = 22;
/// The corner of a slot that holds its count, scaled so digits are as tall as the glyphs.
const COUNT_SIZE: (usize, usize) = (102, 44);
const COUNT_SCALE: f32 = 13.75 / 20.0;

pub const RITUAL_COLUMNS: usize = 12;
pub const RITUAL_ROWS: usize = 10;
const RITUAL_CELL: f32 = 35.2 / 720.0;

/// Two icons this similar in grey are one drawing in two colours.
const ALIKE: f32 = 0.83;
/// Of such icons, those that score this much less than the best one can still be it.
const CLOSE: f32 = 0.04;
/// Equipment that fits a unique's picture worse than this is something else.
const SAME: f32 = 0.8;
/// Below this much colour, in percent of its light, a picture is grey.
const GREY: u32 = 15;
/// A unique that scores less than `SAME` is still right if it is this far ahead of all others.
/// With 0.25, some rare equipment got the name of a unique.
const AHEAD: f32 = 0.3;

/// Icons are compared at this size.
const ICON: usize = 24;

#[derive(Deserialize)]
struct Tab {
    name: String,
    slots: Vec<Slot>,
}

#[derive(Deserialize)]
struct Slot {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// Missing for slots that take any item.
    name: Option<String>,
    #[serde(default)]
    free: bool,
    /// The game draws this slot only when it holds something.
    #[serde(default, rename = "hiddenEmpty")]
    hidden_empty: bool,
}

struct Glyph {
    symbol: char,
    width: usize,
    pixels: Vec<f32>,
}

/// An item picture. Tiers of the same currency share one.
#[derive(Clone)]
pub struct Icon {
    pub names: Vec<String>,
    /// How many squares it covers, across and down.
    size: (usize, usize),
    color: Vec<f32>,
    grey: Vec<f32>,
}

impl Icon {
    /// `rgba` holds `width` * `height` pixels.
    pub fn new(names: Vec<String>, rgba: &[[u8; 4]], width: usize, height: usize) -> Self {
        // Centred in a square, on the blue the game puts behind items.
        let side = width.max(height);
        let mut pixels = vec![[50, 12, 12, 255]; side * side];
        let (left, top) = ((side - width) / 2, (side - height) / 2);
        for (i, [r, g, b, a]) in rgba.iter().copied().enumerate() {
            let pixel = &mut pixels[(top + i / width) * side + left + i % width];
            *pixel = over_blue([r, g, b, a], *pixel);
        }
        let picture = Picture { width: side, height: side, pixels };
        let (color, grey) = icon_features(&picture, 0.0, 0.0, side as f32);
        Self { names, size: (1, 1), color, grey }
    }

    /// Equipment. A narrow picture is in the middle of its squares.
    pub fn gear(name: String, size: (usize, usize), rgba: &[[u8; 4]], width: usize) -> Self {
        let height = rgba.len() / width;
        let square = width.div_ceil(size.0).max(height.div_ceil(size.1));
        let whole = (square * size.0, square * size.1);
        let mut pixels = vec![[50, 12, 12, 255]; whole.0 * whole.1];
        let (left, top) = ((whole.0 - width) / 2, (whole.1 - height) / 2);
        for (i, art) in rgba.iter().enumerate() {
            let pixel = &mut pixels[(top + i / width) * whole.0 + left + i % width];
            *pixel = over_blue(*art, *pixel);
        }
        let picture = Picture { width: whole.0, height: whole.1, pixels };
        let area = (0.0, 0.0, whole.0 as f32, whole.1 as f32);
        // What fills one square is compared together with stackable items.
        let (color, grey) = if size == (1, 1) {
            icon_features(&picture, 0.0, 0.0, square as f32)
        } else {
            gear_features(&picture, area, size)
        };
        Self { names: vec![name], size, color, grey }
    }
}

/// A pixel of an item's picture on what is behind it.
fn over_blue([r, g, b, a]: [u8; 4], mut behind: [u8; 4]) -> [u8; 4] {
    for (under, over) in behind.iter_mut().zip([b, g, r]) {
        let (a, u, o) = (u32::from(a), u32::from(*under), u32::from(over));
        *under = ((o * a + u * (255 - a)) / 255) as u8;
    }
    behind
}

/// The open stash tab and how many of each item it holds.
/// `icons` may be empty; with them, a slot that shows another item than the layout says is caught.
pub fn stash(picture: &Picture, icons: &[Icon]) -> Option<(&'static str, Vec<(String, u32)>)> {
    let icons: Vec<_> = icons.iter().collect();
    let unit = picture.height as f32 / LAYOUT_HEIGHT;
    let (score, tab, offset) = STASH_OFFSETS
        .iter()
        .flat_map(|offset| {
            TABS.iter().map(move |tab| (tab_score(picture, tab, *offset), tab, *offset))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    if score < 0.8 {
        return None;
    }
    let counts = tab.slots.iter().filter_map(|slot| {
        let name = slot.name.as_deref()?;
        let x = (slot.x - slot.w / 2.0 + offset.0) * unit;
        let y = (slot.y - slot.h / 2.0 + offset.1) * unit;
        let count = count(picture, x, y, unit, 190.0)?;
        // The game moves items to other slots between leagues.
        let name = match identify(picture, x, y, slot.w * unit, &icons, 0.05)[..] {
            [icon] if !icon.names.iter().any(|n| n == name) => &icon.names[0],
            _ => name,
        };
        Some((name.to_owned(), count))
    });
    Some((&tab.name, counts.collect()))
}

/// The share of slot edges, 0 to 1, that have a bright frame just outside a dark inside.
fn tab_score(picture: &Picture, tab: &Tab, (dx, dy): (f32, f32)) -> f32 {
    let unit = picture.height as f32 / LAYOUT_HEIGHT;
    let average = |xs: RangeInclusive<usize>, ys: RangeInclusive<usize>| {
        let count = xs.clone().count() * ys.clone().count();
        let sum: f32 = ys.flat_map(|y| xs.clone().map(move |x| picture.light(x, y))).sum();
        sum / count.max(1) as f32
    };
    let (mut found, mut edges) = (0, 0);
    for slot in tab.slots.iter().filter(|s| !s.free && !s.hidden_empty) {
        edges += 4;
        let near = |center: f32, size: f32| ((center - size / 2.0) * unit).round() as usize;
        let (x0, x1) = (near(slot.x + dx, slot.w), near(slot.x + dx, -slot.w));
        let (y0, y1) = (near(slot.y + dy, slot.h), near(slot.y + dy, -slot.h));
        if x0 < 4 || y0 < 4 || x1 + 4 >= picture.width || y1 + 4 >= picture.height {
            continue;
        }
        let row = |y: usize| average(x0 + 6..=x1 - 6, y..=y);
        let column = |x: usize| average(x..=x, y0 + 6..=y1 - 6);
        let brightest = |lines: RangeInclusive<usize>, line: &dyn Fn(usize) -> f32| {
            lines.map(line).fold(0.0, f32::max)
        };
        for (frame, inside) in [
            (brightest(y0 - 3..=y0 + 1, &row), row(y0 + 4)),
            (brightest(y1 - 1..=y1 + 3, &row), row(y1 - 4)),
            (brightest(x0 - 3..=x0 + 1, &column), column(x0 + 4)),
            (brightest(x1 - 1..=x1 + 3, &column), column(x1 - 4)),
        ] {
            found += usize::from(frame > inside + 8.0);
        }
    }
    found as f32 / edges.max(1) as f32
}

/// Reads the white number in the top left corner of a slot. Windows' text recognition misses
/// single digits, so this compares against pictures of the game's digits instead.
/// `floor` is how bright the number must be, 0 to 255.
fn count(picture: &Picture, x: f32, y: f32, unit: f32, floor: f32) -> Option<u32> {
    let (width, height) = COUNT_SIZE;
    let size = |pixels: usize| pixels as f32 * COUNT_SCALE * unit;
    let corner = picture.cut(x, y, size(width), size(height), width, height);
    // The number is white; anything coloured is the item behind it.
    let white: Vec<f32> =
        corner.pixels.iter().map(|[b, g, r, _]| f32::from(*b.min(g).min(r))).collect();
    let brightest = |xs: RangeInclusive<usize>, ys: RangeInclusive<usize>| {
        ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
            .map(|(x, y)| white[y * width + x])
            .fold(0.0, f32::max)
    };

    let mut text = String::new();
    let mut from = 5;
    while text.len() < 7 && !text.ends_with('K') {
        let mut best: Option<(f32, &Glyph, usize)> = None;
        for gap in 0..10 {
            let left = from + gap;
            // Between digits, a gap this wide is a decimal point or the end of the number.
            if !text.is_empty() && gap >= 4 && !has_point(&brightest, left, floor) {
                continue;
            }
            for glyph in GLYPHS.iter().filter(|g| left + g.width <= width) {
                for top in 8..=12 {
                    let right = left + glyph.width - 1;
                    if brightest(left..=right, top + 1..=top + GLYPH_HEIGHT - 2) < floor {
                        continue;
                    }
                    let mut patch: Vec<f32> = (top..top + GLYPH_HEIGHT)
                        .flat_map(|y| &white[y * width + left..=y * width + right])
                        .copied()
                        .collect();
                    normalise(&mut patch);
                    let penalty = if text.is_empty() { 0.0 } else { 0.01 * gap as f32 };
                    let score = dot(&patch, &glyph.pixels) - penalty;
                    if best.is_none_or(|(s, ..)| score > s) {
                        best = Some((score, glyph, left));
                    }
                }
            }
        }
        // Measured: true first digits reach 0.75, true later ones 0.68, and false later ones 0.46.
        let enough = if text.is_empty() { 0.72 } else { 0.57 };
        let Some((_, glyph, left)) = best.filter(|(score, ..)| *score >= enough) else { break };
        if !text.is_empty() && left - from >= 4 {
            text.push('.');
        }
        text.push(glyph.symbol);
        from = left + glyph.width - 2;
    }
    match text.strip_suffix('K') {
        Some(thousands) => Some((thousands.parse::<f64>().ok()? * 1000.0).round() as u32),
        None => text.parse().ok(),
    }
}

/// Whether there is a bright dot at the foot of the digits, just before `left`.
fn has_point(
    brightest: &dyn Fn(RangeInclusive<usize>, RangeInclusive<usize>) -> f32,
    left: usize,
    floor: f32,
) -> bool {
    brightest(left - 3..=left, 24..=28) >= floor
        && brightest(left - 3..=left, 12..=19) < floor / 2.0
}

/// Something in the ritual window.
pub struct Found<'a> {
    /// What it can be, the most likely one first.
    pub icons: Vec<&'a Icon>,
    pub count: u32,
    /// Its first square and how many it covers, across and down.
    pub at: (usize, usize),
    pub size: (usize, usize),
}

/// The squares of the ritual window, in pixels from the picture's corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grid {
    pub left: f32,
    pub top: f32,
    pub cell: f32,
}

pub struct Ritual<'a> {
    pub grid: Grid,
    pub items: Vec<Found<'a>>,
    /// How many squares hold something that is not among the items.
    pub unknown: usize,
}

/// Stackable items in the ritual window, or `None` if it is not open.
/// Of equipment only `uniques` are told apart: the others look alike whatever they are worth.
pub fn ritual<'a>(
    picture: &Picture,
    words: &[Word],
    icons: &'a [Icon],
    uniques: &'a [Icon],
) -> Option<Ritual<'a>> {
    let title = ritual_title(words, picture.height)?;
    let cell = RITUAL_CELL * picture.height as f32;
    let (x, y) = title_center(picture, title);
    let left = x - cell * RITUAL_COLUMNS as f32 / 2.0;
    let top = y + cell * 2.16;
    let unit = picture.height as f32 / LAYOUT_HEIGHT;
    let (small, large): (Vec<_>, Vec<_>) = uniques.iter().partition(|icon| icon.size == (1, 1));
    let small: Vec<_> = icons.iter().chain(small).collect();
    let mut singles = Vec::new();
    // The squares that hold something not recognised yet.
    let mut rest = HashSet::new();
    for row in 0..RITUAL_ROWS {
        for column in 0..RITUAL_COLUMNS {
            let (x, y) = (left + column as f32 * cell, top + row as f32 * cell);
            if is_dark(picture, x, y, cell) {
                continue;
            }
            rest.insert((column, row));
            let icons = identify(picture, x, y, cell, &small, 0.01);
            if !icons.is_empty() {
                // Items the player cannot afford are drawn darker.
                let count = count(picture, x, y, unit, 90.0).unwrap_or(1);
                singles.push(Found { icons, count, at: (column, row), size: (1, 1) });
            }
        }
    }
    let grid = Grid { left, top, cell };
    // The large ones first, because a part of one can look like a rune or a ring.
    let mut items = find_uniques(picture, grid, &large, &mut rest);
    items.extend(singles.into_iter().filter(|single| rest.remove(&single.at)));
    let unknown = rest.len();
    crate::log!(
        "ritual: grid at {left:.0}, {top:.0}, cells of {cell:.1}; {} known, {unknown} not",
        items.len()
    );
    // Without either, the title was the same word elsewhere, as when the window had just closed.
    (!items.is_empty() || has_tribute(words, title, picture.height as f32)).then_some(Ritual {
        grid,
        items,
        unknown,
    })
}

/// Takes the squares of what it finds out of `rest`.
fn find_uniques<'a>(
    picture: &Picture,
    Grid { left, top, cell }: Grid,
    uniques: &[&'a Icon],
    rest: &mut HashSet<(usize, usize)>,
) -> Vec<Found<'a>> {
    let mut by_size: HashMap<_, Vec<&Icon>> = HashMap::new();
    for &icon in uniques {
        by_size.entry(icon.size).or_default().push(icon);
    }
    let squares = |(column, row), (wide, high)| {
        (column..column + wide).flat_map(move |x| (row..row + high).map(move |y| (x, y)))
    };
    let mut found = Vec::new();
    for (&size, icons) in &by_size {
        for column in 0..=RITUAL_COLUMNS.saturating_sub(size.0) {
            for row in 0..=RITUAL_ROWS.saturating_sub(size.1) {
                if !squares((column, row), size).any(|square| rest.contains(&square)) {
                    continue;
                }
                let area = (
                    left + column as f32 * cell,
                    top + row as f32 * cell,
                    size.0 as f32 * cell,
                    size.1 as f32 * cell,
                );
                if let Some((score, icons)) = unique(picture, area, size, icons) {
                    found.push((score, Found { icons, count: 1, at: (column, row), size }));
                }
            }
        }
    }
    // Where two overlap, the better one is right.
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut taken = HashSet::new();
    let mut clear = Vec::new();
    for (_, item) in found {
        let own: Vec<_> = squares(item.at, item.size).collect();
        if own.iter().all(|square| !taken.contains(square)) {
            own.iter().for_each(|square| {
                rest.remove(square);
            });
            taken.extend(own);
            clear.push(item);
        }
    }
    clear
}

/// The unique in this area, if it is one, and how well it fits.
fn unique<'a>(
    picture: &Picture,
    (x, y, width, height): (f32, f32, f32, f32),
    size: (usize, usize),
    icons: &[&'a Icon],
) -> Option<(f32, Vec<&'a Icon>)> {
    let dull = is_grey(picture, x, y, width, height);
    let score = |dx: f32, dy: f32| -> Vec<f32> {
        let (color, grey) = gear_features(picture, (x + dx, y + dy, width, height), size);
        let score = |icon: &&Icon| {
            if dull { dot(&grey, &icon.grey) } else { dot(&color, &icon.color) }
        };
        icons.iter().map(score).collect()
    };
    let mut scores = score(0.0, 0.0);
    let most = |scores: &[f32]| scores.iter().copied().fold(-1.0, f32::max);
    // Most places are not even close, and looking closer takes time.
    if most(&scores) < 0.5 {
        return None;
    }
    let step = width / size.0 as f32 * 0.03;
    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
        let moved = score(dx * step, dy * step);
        scores.iter_mut().zip(moved).for_each(|(best, new)| *best = best.max(new));
    }
    let best = most(&scores);
    let alike = |a: &Icon, b: &Icon| dull && dot(&a.grey, &b.grey) >= ALIKE;
    let found = likely(icons.iter().copied(), scores.iter().copied(), 0.02, alike);
    let others = icons.iter().zip(&scores).filter(|(a, _)| {
        !found.iter().any(|b| std::ptr::eq(**a, *b)) && !found.first().is_some_and(|b| alike(b, a))
    });
    let next = others.map(|(_, score)| *score).fold(-1.0, f32::max);
    // `likely` left out what scores less than 0.7.
    (!found.is_empty() && (best >= SAME || best - next >= AHEAD)).then_some((best, found))
}

/// Skips empty cells quickly.
fn is_dark(picture: &Picture, x: f32, y: f32, size: f32) -> bool {
    let inside = picture.cut(x + size * 0.2, y + size * 0.2, size * 0.6, size * 0.6, 12, 12);
    inside.pixels.iter().all(|[b, g, r, _]| *b.max(g).max(r) < 70)
}

/// Windows mixes up letters that look alike.
fn plain(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase);
    letters.map(|c| if matches!(c, 'i' | '1') { 'l' } else { c }).collect()
}

/// Whether both are next to each other in one line.
fn follows(a: &Word, b: &Word) -> bool {
    let gap = b.x - (a.x + a.width);
    let below = (b.y + b.height / 2.0) - (a.y + a.height / 2.0);
    below.abs() < 0.6 * a.height && (-0.5 * a.height..2.0 * a.height).contains(&gap)
}

/// How many letters must be changed, added or left out to turn one into the other.
fn mistakes(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, a) in a.chars().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, b) in b.iter().enumerate() {
            let changed = corner + usize::from(a != *b);
            corner = row[j + 1];
            row[j + 1] = changed.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// The one name that Windows most likely misread as `read`. Never one with a number: levels and
/// tiers differ by a single digit.
fn misread<'a>(read: &str, known: &HashMap<String, &'a str>) -> Option<&'a str> {
    let limit = (read.len() / 5).min(3);
    let names = known.iter().filter(|(_, name)| !name.contains(|c: char| c.is_ascii_digit()));
    let mut close: Vec<_> = names
        .filter(|(plain, _)| plain.len().abs_diff(read.len()) <= limit)
        .map(|(plain, name)| (mistakes(read, plain), *name))
        .filter(|(count, _)| *count <= limit)
        .collect();
    close.sort_unstable();
    match close[..] {
        [(_, name)] => Some(name),
        [(best, name), (next, _), ..] if next >= best + 2 => Some(name),
        _ => None,
    }
}

/// "Stack Size: 14/5,000" is 14.
fn stack_size(line: &[Word]) -> Option<u32> {
    let text: String = line.iter().map(|word| word.text.as_str()).collect();
    let count = text.split_once(':')?.1.split_once('/')?.0;
    count.replace(['I', 'l', '|'], "1").replace([',', '.'], "").parse().ok()
}

/// Reads the line with the stack size again, enlarged: Windows leaves out long numbers in small
/// letters. `line` is what it read of it.
pub fn larger_stack_size(picture: &Picture, line: &[Word]) -> Option<u32> {
    let first = line.first()?;
    let (x, y) = (first.x - first.height, first.y - first.height);
    let (width, height) = (first.height * 24.0, first.height * 3.0);
    [2.0, 3.0].into_iter().find_map(|scale| {
        let size = |length: f32| (length * scale) as usize;
        let words = picture.cut(x, y, width, height, size(width), size(height)).words().ok()?;
        words.chunk_by(follows).find_map(stack_size)
    })
}

/// The item whose name is nearest to the mouse, on a line of its own like the title of the game's
/// description, and how many are in the stack if it says so. The game does not copy every item.
/// `larger` reads a line again whose stack size is missing. `height` is that of the screen.
pub fn hovered<'a>(
    words: &[Word],
    known: impl Iterator<Item = &'a str>,
    mouse: (f32, f32),
    height: usize,
    larger: impl Fn(&[Word]) -> Option<u32>,
) -> Option<(String, Option<u32>)> {
    let known: HashMap<String, &str> = known.map(|name| (plain(name), name)).collect();
    let height = height as f32;
    let near = words.chunk_by(follows).filter_map(|line| {
        let name: String = line.iter().map(|word| plain(&word.text)).collect();
        let (first, last) = (line.first()?, line.last()?);
        let x = (first.x + last.x + last.width) / 2.0 - mouse.0;
        let y = first.y + first.height / 2.0 - mouse.1;
        // A description opens above its item, and up to half its width beside it.
        (x.abs() < 0.25 * height && y.abs() < 0.6 * height).then_some((x.hypot(y), name, line))
    });
    let mut lines: Vec<_> = near.collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut names = lines.iter().map(|(_, name, _)| name);
    let exact = names.clone().find_map(|name| known.get(name).copied());
    let name = exact.or_else(|| names.find_map(|name| misread(name, &known)))?;
    let stack = lines.iter().find(|(_, text, _)| text.starts_with(&plain("Stack Size")));
    let count = stack.and_then(|(.., line)| stack_size(line).or_else(|| larger(line)));
    Some((name.to_owned(), count))
}

/// What an expedition gives for its runes: lines such as "3x Exalted Orb", with nothing beside them.
/// Its title is in a handwriting that Windows cannot read, so only the lines tell what it is.
pub fn rewards<'a>(words: &[Word], known: impl Iterator<Item = &'a str>) -> Vec<(String, u32)> {
    let known: HashMap<String, &str> = known.map(|name| (plain(name), name)).collect();
    let lines = words.chunk_by(follows);
    let read = |line: &[Word]| {
        let (count, name) = line.split_first()?;
        let count = count.text.strip_suffix(['x', 'X'])?.replace(['I', 'l', '|'], "1");
        let name: String = name.iter().map(|word| plain(&word.text)).collect();
        Some((known.get(&name)?.to_string(), count.parse().ok()?))
    };
    lines.filter_map(read).collect()
}

/// Windows may take part of the frame for a full stop.
fn is_favours(word: &Word) -> bool {
    word.text.trim_matches(|c: char| !c.is_alphanumeric()).eq_ignore_ascii_case("favours")
}

/// The window shows the player's tribute right below its title.
fn has_tribute(words: &[Word], title: &Word, height: f32) -> bool {
    let center = |word: &Word| (word.x + word.width / 2.0, word.y + word.height / 2.0);
    words.iter().filter(|word| word.text.to_lowercase().contains("tribute")).any(|word| {
        let ((x, y), (left, top)) = (center(word), center(title));
        (x - left).abs() < 0.1 * height && (0.04..0.1).contains(&((y - top) / height))
    })
}

/// The ritual window's title. `height` is that of the screen.
pub fn ritual_title(words: &[Word], height: usize) -> Option<&Word> {
    let height = height as f32;
    // Other text on the screen can have the word too, but smaller.
    let titles = words.iter().filter(|word| is_favours(word) && word.height > 0.011 * height);
    titles.max_by(|a, b| {
        let tribute = |title| has_tribute(words, title, height);
        tribute(a).cmp(&tribute(b)).then_with(|| a.height.total_cmp(&b.height))
    })
}

/// In a picture of the whole screen Windows places a word up to 60 pixels beside where it is, which
/// would shift the grid by most of a cell. Reading only the part around it gets that right.
fn title_center(picture: &Picture, title: &Word) -> (f32, f32) {
    let (x, y) = (title.x - title.height * 4.0, title.y - title.height);
    let (width, height) = (title.width + title.height * 8.0, title.height * 3.0);
    let mut center = (title.x + title.width / 2.0, title.y + title.height / 2.0);
    for scale in [1.0, 2.0, 1.5] {
        let size = |length: f32| (length * scale) as usize;
        let around = picture.cut(x, y, width, height, size(width), size(height));
        let words = around.words().unwrap_or_default();
        if let Some(word) = words.iter().find(|word| is_favours(word)) {
            center =
                (x + (word.x + word.width / 2.0) / scale, y + (word.y + word.height / 2.0) / scale);
            // With a full stop it is wider than it should be.
            if word.text.chars().all(char::is_alphanumeric) {
                break;
            }
        }
    }
    center
}

/// The items whose picture is in this square, the most likely one first. None if it is no known one.
/// Those that score less than `margin` below it are among them.
fn identify<'a>(
    picture: &Picture,
    x: f32,
    y: f32,
    size: f32,
    icons: &[&'a Icon],
    margin: f32,
) -> Vec<&'a Icon> {
    let mut scores = vec![(-1.0f32, -1.0f32); icons.len()];
    for scale in [0.94, 1.0] {
        for dx in [-0.04, 0.0, 0.04] {
            for dy in [-0.04, 0.0, 0.04] {
                let edge = (1.0 - scale) / 2.0;
                let (left, top) = (x + (dx + edge) * size, y + (dy + edge) * size);
                let (color, grey) = icon_features(picture, left, top, size * scale);
                for (icon, best) in icons.iter().zip(&mut scores) {
                    best.0 = best.0.max(dot(&color, &icon.color));
                    best.1 = best.1.max(dot(&grey, &icon.grey));
                }
            }
        }
    }
    // Omens of one family differ only in colour, and what the player cannot afford has none.
    if is_grey(picture, x, y, size, size) {
        let alike = |a: &Icon, b: &Icon| dot(&a.grey, &b.grey) >= ALIKE;
        likely(icons.iter().copied(), scores.iter().map(|s| s.1), margin, alike)
    } else {
        likely(icons.iter().copied(), scores.iter().map(|s| s.0), margin, |_, _| false)
    }
}

/// The best icon if it is good enough, with those that score as high or are `alike`.
fn likely<'a>(
    icons: impl Iterator<Item = &'a Icon>,
    scores: impl Iterator<Item = f32>,
    margin: f32,
    alike: impl Fn(&Icon, &Icon) -> bool,
) -> Vec<&'a Icon> {
    let mut ranked: Vec<_> = icons.zip(scores).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let Some(&(first, best)) = ranked.first() else { return Vec::new() };
    let (found, others): (Vec<_>, Vec<_>) = ranked.into_iter().partition(|(icon, score)| {
        best - score < margin || (best - score < CLOSE && alike(first, icon))
    });
    // Its own family does not make it doubtful that it is one of them.
    let next = others.iter().find(|(icon, _)| !alike(first, icon));
    let lead = best - next.map_or(-1.0, |(_, score)| *score);
    if best < 0.8 && (best < 0.7 || lead < 0.15) {
        return Vec::new();
    }
    found.into_iter().map(|(icon, _)| icon).collect()
}

/// Whether what is in the area has no colour. The squares themselves are a dark blue.
fn is_grey(picture: &Picture, x: f32, y: f32, width: f32, height: f32) -> bool {
    let (left, top) = (x + width * 0.1, y + height * 0.1);
    let inside = picture.cut(left, top, width * 0.8, height * 0.8, 40, 40);
    let (mut color, mut light) = (0u32, 0u32);
    for [b, g, r, _] in inside.pixels {
        let most = b.max(g).max(r);
        if most >= 70 {
            color += u32::from(most - b.min(g).min(r));
            light += u32::from(most);
        }
    }
    color * 100 < light * GREY
}

/// What icons are compared by, in colour and in grey. Leaves out the corner with the count, the one
/// where the ritual window puts a badge, and the edge, which it can give a gold frame.
fn icon_features(picture: &Picture, x: f32, y: f32, size: f32) -> (Vec<f32>, Vec<f32>) {
    features(picture, (x, y, size, size), |row, column| {
        let edge = [row, column].iter().any(|at| *at < 2 || *at >= ICON - 2);
        edge || (row < 9 && column < 13) || (row >= 14 && column >= 15)
    })
}

/// The same for equipment. Leaves out the ornaments that show its rarity in two corners.
fn gear_features(
    picture: &Picture,
    area: (f32, f32, f32, f32),
    (wide, high): (usize, usize),
) -> (Vec<f32>, Vec<f32>) {
    // A third of a square.
    let (across, down) = (ICON.div_ceil(3 * wide), ICON.div_ceil(3 * high));
    features(picture, area, |row, column| {
        let edge = [row, column].iter().any(|at| *at < 1 || *at >= ICON - 1);
        let last = row >= ICON - down && column >= ICON - across;
        edge || (row < down && column < across) || last
    })
}

fn features(
    picture: &Picture,
    (x, y, width, height): (f32, f32, f32, f32),
    skip: impl Fn(usize, usize) -> bool,
) -> (Vec<f32>, Vec<f32>) {
    // Averaging 4x4 samples keeps large icons from being reduced to scattered pixels.
    let fine = picture.cut(x, y, width, height, ICON * 4, ICON * 4);
    let (mut color, mut grey) =
        (Vec::with_capacity(ICON * ICON * 3), Vec::with_capacity(ICON * ICON));
    for row in 0..ICON {
        for column in 0..ICON {
            if skip(row, column) {
                continue;
            }
            let mut sum = [0.0; 3];
            for i in 0..16 {
                let pixel = fine.at(column * 4 + i % 4, row * 4 + i / 4);
                for (sum, value) in sum.iter_mut().zip(pixel) {
                    *sum += f32::from(value);
                }
            }
            color.extend(sum);
            grey.push(sum.iter().sum());
        }
    }
    normalise(&mut color);
    normalise(&mut grey);
    (color, grey)
}

/// Whether the inventory is open, by its title. Gold lying on the ground looks like the player's.
pub fn inventory_open(picture: &Picture, words: &[Word]) -> bool {
    let (width, height) = (picture.width as f32, picture.height as f32);
    words.iter().any(|word| {
        word.text.eq_ignore_ascii_case("inventory")
            && (0.2..0.6).contains(&((width - word.x) / height))
            && word.y < 0.09 * height
    })
}

/// The player's gold, shown under the open inventory.
pub fn gold(picture: &Picture, words: &[Word]) -> Option<u64> {
    let (width, height) = (picture.width as f32, picture.height as f32);
    let number = |words: &[Word], x: f32, y: f32, scale: f32| {
        words
            .iter()
            .filter(|word| {
                let from_right = (width - x - word.x * scale) / height;
                let down = (y + word.y * scale) / height;
                (0.3..0.75).contains(&from_right) && (0.79..0.9).contains(&down)
            })
            .inspect(|word| crate::log!("gold: \"{}\" where the amount should be", word.text))
            .find_map(|word| gold_amount(&word.text))
    };
    number(words, 0.0, 0.0, 1.0).or_else(|| {
        // Small text is often missed in a full picture, but found when enlarged.
        let (x, y, w, h) = (width - 0.75 * height, 0.78 * height, 0.45 * height, 0.12 * height);
        let enlarged = picture.cut(x, y, w, h, (w * 3.0) as usize, (h * 3.0) as usize);
        number(&enlarged.words().ok()?, x, y, 1.0 / 3.0)
    })
}

/// Accepts "844,302" but not "12/34" or "1,54".
fn gold_amount(text: &str) -> Option<u64> {
    let groups: Vec<&str> = text.split([',', '.']).collect();
    let valid = groups.iter().all(|g| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit()))
        && groups.iter().skip(1).all(|g| g.len() == 3)
        && (groups.len() > 1 || text.len() == 3);
    if valid { groups.concat().parse().ok() } else { None }
}

/// How full the XP bar at the bottom is, 0 to 1. `None` if something covers it.
pub fn xp(picture: &Picture) -> Option<f64> {
    let height = picture.height as f32;
    let margin = (0.534 * height) as usize;
    let y = (0.9917 * height) as usize;
    let bar = margin..picture.width.checked_sub(margin)?;
    let length = bar.len();
    let light = |x: usize| picture.light(x, y);
    let full = |x: &usize| light(*x) > 95.0;
    // The empty part is dim (45 to 60), not black: that is a loading screen or a window in front.
    let empty = |x: &usize| (38.0..=95.0).contains(&light(*x));
    // The split that puts the most full pixels left of it and empty pixels right of it.
    let mut fitting = bar.clone().filter(empty).count();
    let (mut best, mut split) = (fitting, 0);
    for (i, x) in bar.enumerate() {
        fitting = fitting + usize::from(full(&x)) - usize::from(empty(&x));
        if fitting > best {
            (best, split) = (fitting, i + 1);
        }
    }
    let clean = split > 0 && split < length && best as f32 >= 0.93 * length as f32;
    crate::log!("XP bar: {best} of {length} pixels fit, full up to {split}, row {y}");
    clean.then(|| split as f64 / length as f64)
}

/// Shifts to an average of 0 and scales to length 1, so `dot` gives a correlation.
fn normalise(values: &mut [f32]) {
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    values.iter_mut().for_each(|v| *v -= mean);
    let length = values.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-3);
    values.iter_mut().for_each(|v| *v /= length);
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    // Eight separate sums let the compiler use vector instructions; this is where the time goes.
    let (a, a_rest) = a.as_chunks::<8>();
    let (b, b_rest) = b.as_chunks::<8>();
    let mut sums = [0.0; 8];
    for (a, b) in a.iter().zip(b) {
        for i in 0..8 {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().sum::<f32>() + a_rest.iter().zip(b_rest).map(|(a, b)| a * b).sum::<f32>()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: [u8; 4] = [20, 20, 20, 0];

    fn blank(width: usize, height: usize) -> Picture {
        Picture { width, height, pixels: vec![DARK; width * height] }
    }

    fn fill(picture: &mut Picture, x: usize, y: usize, w: usize, h: usize, light: u8) {
        for row in y..y + h {
            picture.pixels[row * picture.width + x..][..w].fill([light, light, light, 0]);
        }
    }

    /// Draws a stash tab as the game would at 2095 pixels high, where counts are glyph sized.
    fn draw_tab(tab: &Tab, counts: &[&str]) -> Picture {
        let mut picture = blank(1400, 2095);
        let unit = 2095.0 / LAYOUT_HEIGHT;
        for (i, slot) in tab.slots.iter().enumerate() {
            let at = |center: f32, size: f32| ((center - size / 2.0) * unit).round() as usize;
            let (x, y) = (at(slot.x, slot.w), at(slot.y, slot.h));
            let (w, h) = (at(slot.x, -slot.w) - x, at(slot.y, -slot.h) - y);
            fill(&mut picture, x - 1, y - 1, w + 2, h + 2, 90);
            fill(&mut picture, x + 2, y + 2, w - 4, h - 4, 20);
            let mut left = x + 9;
            for symbol in counts.get(i).copied().unwrap_or_default().chars() {
                if symbol == '.' {
                    fill(&mut picture, left + 1, y + 25, 4, 4, 255);
                    left += 5;
                    continue;
                }
                let mut data = include_bytes!("../assets/digits.bin").as_slice();
                for _ in 0.."0123456789K".find(symbol).unwrap() {
                    data = &data[1 + usize::from(data[0]) * GLYPH_HEIGHT..];
                }
                let width = usize::from(data[0]);
                for (j, light) in data[1..=width * GLYPH_HEIGHT].iter().enumerate() {
                    fill(&mut picture, left + j % width, y + 10 + j / width, 1, 1, *light);
                }
                left += width - 1;
            }
        }
        picture
    }

    #[test]
    fn reads_every_kind_of_tab() {
        let counts = ["1", "", "20", "13.2K", "987", "65", "4"];
        for tab in TABS.iter() {
            let (name, items) = stash(&draw_tab(tab, &counts), &[]).expect(&tab.name);
            assert_eq!(name, tab.name);
            let expected = [Some(1), None, Some(20), Some(13_200), Some(987), Some(65), Some(4)];
            let expected: Vec<_> = tab
                .slots
                .iter()
                .zip(expected)
                .filter_map(|(slot, count)| Some((slot.name.clone()?, count?)))
                .collect();
            assert_eq!(items, expected, "{name}");
        }
        assert!(stash(&blank(1920, 1080), &[]).is_none());
    }

    #[test]
    fn reads_xp_bar() {
        let mut picture = blank(1920, 1080);
        fill(&mut picture, 0, 1060, 1920, 20, 50);
        let (left, width) = (576, 768);
        assert_eq!(xp(&picture), None);
        fill(&mut picture, left, 1060, width / 4, 20, 160);
        assert!((xp(&picture).unwrap() - 0.25).abs() < 0.001);
        // Something in front of the bar.
        fill(&mut picture, left + width / 2, 1060, width / 4, 20, 160);
        assert_eq!(xp(&picture), None);
        assert_eq!(xp(&blank(300, 1080)), None);
    }

    #[test]
    fn knows_an_open_inventory() {
        let title = |text: &str, x, y| Word { text: text.into(), x, y, width: 90.0, height: 14.0 };
        let open = |word| inventory_open(&blank(1920, 1080), &[word]);
        assert!(open(title("INVENTORY", 1527.0, 62.0)));
        assert!(!open(title("COSMETICS", 1527.0, 62.0)));
        // The chat and the middle of the screen.
        assert!(!open(title("inventory", 100.0, 62.0)));
        assert!(!open(title("inventory", 1527.0, 600.0)));
    }

    #[test]
    fn accepts_only_whole_gold_amounts() {
        assert_eq!(gold_amount("1,547,245"), Some(1_547_245));
        assert_eq!(gold_amount("950"), Some(950));
        for text in ["12/34", "1,54", "54", "", ",123", "1,2a3"] {
            assert_eq!(gold_amount(text), None, "{text}");
        }
    }

    #[test]
    fn reads_the_rewards_of_an_expedition() {
        let word = |text: &str, x: f32, y: f32| Word {
            text: text.into(),
            x,
            y,
            width: 11.0 * text.len() as f32,
            height: 23.0,
        };
        // As Windows read them in the game: a 1 as I, an l as I.
        let words = [
            word("Ruwes", 303.0, 120.0),
            word("IX", 625.0, 186.0),
            word("Swift", 658.0, 181.0),
            word("AIloy", 732.0, 181.0),
            word("3x", 611.0, 256.0),
            word("Exalted", 649.0, 251.0),
            word("Orb", 748.0, 251.0),
            // Someone in the chat.
            word("Name:", 60.0, 400.0),
            word("5x", 125.0, 400.0),
            word("Exalted", 152.0, 400.0),
            word("Orb", 240.0, 400.0),
            word("2x", 60.0, 450.0),
            word("Exalted", 90.0, 450.0),
            word("Orb", 178.0, 450.0),
            word("please", 220.0, 450.0),
            word("4x", 60.0, 500.0),
            word("Unknown", 90.0, 500.0),
        ];
        let known = ["Swift Alloy", "Exalted Orb", "Orb of Alchemy"];
        let found = rewards(&words, known.into_iter());
        assert_eq!(found, [("Swift Alloy".to_owned(), 1), ("Exalted Orb".to_owned(), 3)]);
    }

    #[test]
    fn finds_the_name_of_the_item_under_the_mouse() {
        let word = |text: &str, x, y| {
            let width = text.len() as f32 * 12.0;
            Word { text: text.into(), x, y, width, height: 24.0 }
        };
        let words = [
            word("Exped", 760.0, 25.0),
            word("Expedition", 220.0, 260.0),
            word("Logbook", 350.0, 260.0),
            // Its description has names too, but not alone on a line.
            word("Take", 200.0, 330.0),
            word("Verisium", 260.0, 330.0),
            // On the ground, further away.
            word("Exalted", 700.0, 700.0),
            word("Orb", 790.0, 700.0),
        ];
        let known = || ["Expedition Logbook", "Verisium", "Exalted Orb"].into_iter();
        let at = |mouse| hovered(&words, known(), mouse, 1600, |_| None).map(|(name, _)| name);
        assert_eq!(at((290.0, 500.0)).as_deref(), Some("Expedition Logbook"));
        assert_eq!(at((760.0, 720.0)).as_deref(), Some("Exalted Orb"));
        assert_eq!(at((2400.0, 500.0)), None);
    }

    #[test]
    fn reads_the_stack_size_of_the_item_under_the_mouse() {
        let read = |count: &str| {
            let word = |text: &str, x, y| {
                let width = text.len() as f32 * 12.0;
                Word { text: text.into(), x, y, width, height: 24.0 }
            };
            let words = [
                word("Runic", 100.0, 100.0),
                word("Alloy", 170.0, 100.0),
                word("Stack", 90.0, 150.0),
                word("Size:", 160.0, 150.0),
                word(count, 230.0, 150.0),
            ];
            hovered(&words, ["Runic Alloy"].into_iter(), (160.0, 300.0), 1600, |_| None).unwrap().1
        };
        assert_eq!(read("14/5,000"), Some(14));
        assert_eq!(read("I2,1l5/5,000"), Some(12115));
        // Without its stroke this could be anything.
        assert_eq!(read("1415000"), None);
    }

    #[test]
    fn forgives_misread_names_but_not_numbers() {
        let read = |text: &str| {
            let word = Word { text: text.into(), x: 0.0, y: 0.0, width: 300.0, height: 24.0 };
            let known = [
                "Zarokh's Revolt",
                "Esh's Prowess",
                "Thaumaturgic Flux (Level 2)",
                "Thaumaturgic Flux (Level 12)",
                "Lesser Mind Rune",
                "Lesser Body Rune",
            ];
            hovered(&[word], known.into_iter(), (150.0, 100.0), 1600, |_| None)
                .map(|(name, _)| name)
        };
        // As Windows read them.
        assert_eq!(read("ZAROI<WS REVOLT").as_deref(), Some("Zarokh's Revolt"));
        assert_eq!(read("Esws PROWESS").as_deref(), Some("Esh's Prowess"));
        let flux = read("Thaumaturgic Flux (Level I2)");
        assert_eq!(flux.as_deref(), Some("Thaumaturgic Flux (Level 12)"));
        assert_eq!(read("Thaumaturgic Flux (Level 13)"), None);
        // As close to one as to the other.
        assert_eq!(read("Lesser Bind Rune"), Some("Lesser Mind Rune".to_owned()));
        assert_eq!(read("Lesser Bond Rune"), None);
    }

    #[test]
    fn tells_the_ritual_title_from_other_words() {
        let word =
            |text: &str, x, y, width, height| Word { text: text.into(), x, y, width, height };
        let at = |words: &[Word]| ritual_title(words, 1600).map(|title| title.x);
        // As Windows read a real window, whose title came after the same word elsewhere.
        let other = || word("Favours", 1080.0, 536.0, 70.0, 20.0);
        let title = || word("FAVOURS.", 757.0, 177.0, 177.0, 33.0);
        let tribute = || word("TRIBUTE", 855.0, 288.0, 131.0, 27.0);
        assert_eq!(at(&[other(), title(), tribute()]), Some(757.0));
        assert_eq!(at(&[other(), title()]), Some(757.0));
        assert_eq!(at(&[word("FAVOURS", 757.0, 177.0, 146.0, 27.0)]), Some(757.0));
        // Too small for the title.
        assert_eq!(at(&[word("favours", 90.0, 900.0, 60.0, 14.0), tribute()]), None);
    }

    #[test]
    fn finds_the_true_place_of_the_ritual_title() {
        let image = include_bytes!("../assets/test-ritual-title.png");
        let image = image::load_from_memory(image).unwrap().into_rgba8();
        let pixels = image.as_raw().as_chunks().0.iter().map(|[r, g, b, _]| [*b, *g, *r, 0]);
        let picture = Picture { width: 560, height: 200, pixels: pixels.collect() };
        // As Windows placed it in pictures of the whole screen. It is at 202 to 353.
        for (x, height) in [(178.0, 28.0), (155.0, 34.0), (260.0, 37.0)] {
            let word = Word { text: "FAVOURS".into(), x, y: 86.0, width: 153.0, height };
            let (x, y) = title_center(&picture, &word);
            assert!((x - 277.5).abs() < 2.0 && (y - 99.5).abs() < 2.0, "{x} {y}");
        }
        // Where nothing can be read, the first answer has to do.
        let word = Word { text: "FAVOURS".into(), x: 20.0, y: 10.0, width: 40.0, height: 8.0 };
        assert_eq!(title_center(&blank(300, 200), &word), (40.0, 14.0));
    }

    #[test]
    fn finds_uniques_in_the_ritual_window() {
        let art = |seed: usize| -> Vec<[u8; 4]> {
            // Two squares wide and three high.
            (0..128 * 192)
                .map(|i| ((i / 128 / 16) * 8 + i % 128 / 16 + 1) * (seed * 2 + 3) * 7919 % 251)
                .map(|v| [v as u8, (v * 7 % 256) as u8, (v * 13 % 256) as u8, 255])
                .collect()
        };
        let gear = |seed: usize| Icon::gear(seed.to_string(), (2, 3), &art(seed), 128);
        let mut picture = blank(1400, 1309);
        let title = Word { text: "FAVOURS".into(), x: 560.0, y: 100.0, width: 200.0, height: 20.0 };
        let (left, top) = (660 - 6 * 64, 110 + 138);
        for (seed, column, row) in [(1, 0, 0), (2, 2, 1), (7, 5, 5)] {
            for (i, [r, g, b, _]) in art(seed).into_iter().enumerate() {
                let (x, y) = (left + column * 64 + i % 128, top + row * 64 + i / 128);
                picture.pixels[y * 1400 + x] = [b, g, r, 0];
            }
        }
        let uniques = [gear(0), gear(1), gear(2)];
        let found = ritual(&picture, &[title], &[], &uniques).unwrap();
        let mut names: Vec<_> =
            found.items.iter().map(|item| (&*item.icons[0].names[0], item.at, item.size)).collect();
        names.sort();
        assert_eq!(names, [("1", (0, 0), (2, 3)), ("2", (2, 1), (2, 3))]);
        // The third one is a rare, so its six squares stay unknown.
        assert_eq!(found.unknown, 6);
    }

    /// A ring can look somewhat like a rune. The rune must not win only because it is compared first.
    #[test]
    fn compares_small_uniques_with_stackable_items() {
        let block = |i: usize, seed: usize| ((i / 64 / 8) * 8 + i % 64 / 8 + 1) * seed * 7919 % 200;
        let ring: Vec<[u8; 4]> = (0..64 * 64).map(|i| [block(i, 3) as u8, 90, 60, 255]).collect();
        // The same drawing with some of it changed.
        let rune: Vec<[u8; 4]> = (0..64 * 64)
            .map(|i| if i % 64 < 48 { ring[i] } else { [block(i, 11) as u8, 90, 60, 255] })
            .collect();
        let mut picture = blank(1400, 1309);
        for (i, [r, g, b, _]) in ring.iter().copied().enumerate() {
            picture.pixels[(248 + i / 64) * 1400 + 276 + i % 64] = [b, g, r, 0];
        }
        let title = Word { text: "FAVOURS".into(), x: 560.0, y: 100.0, width: 200.0, height: 20.0 };
        let icons = [Icon::new(vec!["rune".into()], &rune, 64, 64)];
        let uniques = [Icon::gear("ring".into(), (1, 1), &ring, 64)];
        let name = |uniques: &[Icon]| {
            let words = [Word { text: title.text.clone(), ..title }];
            ritual(&picture, &words, &icons, uniques).unwrap().items[0].icons[0].names[0].clone()
        };
        assert_eq!(name(&[]), "rune");
        assert_eq!(name(&uniques), "ring");
    }

    /// The game's colours differ a bit from the picture's. That is fine if nothing else comes close.
    /// And a part of something big can look like a ring or a rune.
    #[test]
    fn finds_a_changed_unique_and_nothing_small_on_it() {
        let block = |i: usize, seed: usize| {
            (((i / 128 / 16) * 8 + i % 128 / 16 + 1) * seed * 7919 % 200) as u8
        };
        let art = |seed: usize| -> Vec<[u8; 4]> {
            (0..128 * 128).map(|i| [block(i, seed), 90, 60, 255]).collect()
        };
        let helmet = art(3);
        let part = |left: usize| -> Vec<_> {
            (0..64 * 64).map(|i| helmet[(i / 64 + 64) * 128 + left + i % 64]).collect()
        };
        let mut picture = blank(1400, 1309);
        for (i, [r, g, b, _]) in helmet.iter().copied().enumerate() {
            let r = if i / 128 < 40 { block(i, 11) } else { r };
            picture.pixels[(248 + i / 128) * 1400 + 276 + i % 128] = [b, g, r, 0];
        }
        let title = Word { text: "FAVOURS".into(), x: 560.0, y: 100.0, width: 200.0, height: 20.0 };
        let gear = |name: &str, art: &[[u8; 4]]| Icon::gear(name.into(), (2, 2), art, 128);
        let uniques = [
            gear("helmet", &helmet),
            gear("other", &art(7)),
            Icon::gear("ring".into(), (1, 1), &part(0), 64),
        ];
        let icons = [Icon::new(vec!["rune".into()], &part(64), 64, 64)];
        let found = ritual(&picture, &[title], &icons, &uniques).unwrap();
        let names: Vec<_> = found.items.iter().map(|i| (&*i.icons[0].names[0], i.at)).collect();
        assert_eq!(names, [("helmet", (0, 0))]);
        assert_eq!(found.unknown, 0);
    }

    /// Most of a family still differ enough in light and shade to be told apart without colour.
    #[test]
    fn names_only_the_grey_omen_that_fits_best() {
        let light = |i: usize, seed: usize| ((i / 64 / 8) * 8 + i % 64 / 8 + 1) * seed * 7919 % 200;
        // The same drawing with a part of it changed.
        let art = |seed: usize| -> Vec<[u8; 4]> {
            let light = |i: usize| light(i, if i % 64 < 20 { seed } else { 3 }) as u8;
            (0..64 * 64).map(|i| [light(i), light(i), light(i), 255]).collect()
        };
        let icons = [("first", 3), ("second", 11)]
            .map(|(name, seed)| Icon::new(vec![name.into()], &art(seed), 64, 64));
        assert!(dot(&icons[0].grey, &icons[1].grey) >= ALIKE);
        let mut picture = blank(64, 64);
        for (pixel, [r, g, b, _]) in picture.pixels.iter_mut().zip(art(11)) {
            *pixel = [b, g, r, 0];
        }
        let found = identify(&picture, 0.0, 0.0, 64.0, &icons.iter().collect::<Vec<_>>(), 0.01);
        assert_eq!(found.iter().map(|icon| &*icon.names[0]).collect::<Vec<_>>(), ["second"]);
    }

    /// Omens come in families: one drawing in several colours. What the player cannot afford is
    /// drawn grey, so then it can be any of them.
    #[test]
    fn names_the_whole_family_of_a_grey_omen() {
        let block = |i: usize, seed: usize| ((i / 64 / 8) * 8 + i % 64 / 8 + 1) * seed * 7919 % 200;
        let tinted = |seed: usize, [r, g, b]: [usize; 3]| -> Vec<[u8; 4]> {
            let light = (0..64 * 64).map(|i| block(i, seed) + 40);
            light.map(|v| [v * r / 100, v * g / 100, v * b / 100, 255].map(|c| c as u8)).collect()
        };
        let (yellow, blue) = (tinted(3, [100, 90, 30]), tinted(3, [40, 60, 100]));
        let other = tinted(11, [100, 90, 30]);
        let icons: Vec<Icon> = [("yellow", &yellow), ("blue", &blue), ("other", &other)]
            .map(|(name, art)| Icon::new(vec![name.into()], art, 64, 64))
            .into();
        let names = |art: &[[u8; 4]]| -> Vec<&str> {
            let mut picture = blank(64, 64);
            for (pixel, [r, g, b, _]) in picture.pixels.iter_mut().zip(art) {
                *pixel = [*b, *g, *r, 0];
            }
            let mut names: Vec<_> =
                identify(&picture, 0.0, 0.0, 64.0, &icons.iter().collect::<Vec<_>>(), 0.01)
                    .iter()
                    .map(|icon| icon.names[0].as_str())
                    .collect();
            names.sort();
            names
        };
        let grey = |art: &[[u8; 4]]| -> Vec<[u8; 4]> {
            let light = |p: &[u8; 4]| p[..3].iter().map(|c| u32::from(*c)).sum::<u32>() / 4;
            art.iter().map(|p| [light(p) as u8; 4]).collect()
        };
        assert_eq!((names(&yellow), names(&blue)), (vec!["yellow"], vec!["blue"]));
        assert_eq!(names(&grey(&yellow)), ["blue", "yellow"]);
        assert_eq!(names(&grey(&blue)), ["blue", "yellow"]);
        assert_eq!(names(&grey(&other)), ["other"]);
    }

    #[test]
    fn finds_omens_in_the_ritual_window() {
        let art = |seed: usize| -> Vec<[u8; 4]> {
            // Blocks of colour that differ for every seed.
            (0..64 * 64)
                .map(|i| ((i / 64 / 12) * 6 + i % 64 / 12 + 1) * (seed * 2 + 3) * 7919 % 251)
                .map(|v| [v as u8, (v * 7 % 256) as u8, (v * 13 % 256) as u8, 255])
                .collect()
        };
        let icons: Vec<Icon> =
            (0..3).map(|i| Icon::new(vec![i.to_string()], &art(i), 64, 64)).collect();
        // 64 pixel cells.
        let mut picture = blank(1400, 1309);
        let title = Word { text: "FAVOURS".into(), x: 560.0, y: 100.0, width: 200.0, height: 20.0 };
        let (left, top) = (660 - 6 * 64, 110 + 138);
        for (seed, column, row) in [(1, 0, 0), (2, 5, 9), (7, 3, 3)] {
            for (i, [r, g, b, _]) in art(seed).into_iter().enumerate() {
                let (x, y) = (left + column * 64 + i % 64, top + row * 64 + i / 64);
                picture.pixels[y * 1400 + x] = [b, g, r, 0];
            }
        }
        let Ritual { grid, items: found, unknown } =
            ritual(&picture, &[title], &icons, &[]).unwrap();
        assert!((grid.left - left as f32).abs() < 2.0 && (grid.cell - 64.0).abs() < 0.1);
        // The third one is like none of the pictures.
        assert_eq!(unknown, 1);
        let names: Vec<_> = found
            .iter()
            .map(|found| (found.icons.len(), &*found.icons[0].names[0], found.at.0, found.at.1))
            .collect();
        assert_eq!(names, [(1, "1", 0, 0), (1, "2", 5, 9)]);
        // Two pictures that cannot be told apart.
        let mut icons = icons;
        icons.push(Icon::new(vec!["twin".into()], &art(1), 64, 64));
        let found = ritual(
            &picture,
            &[Word { text: "FAVOURS".into(), x: 560.0, y: 100.0, width: 200.0, height: 20.0 }],
            &icons,
            &[],
        )
        .unwrap();
        assert_eq!([0, 1].map(|i| found.items[i].icons.len()), [2, 1]);
        assert!(ritual(&picture, &[], &icons, &[]).is_none());

        // The same word elsewhere, over a game scene: nothing known, and no tribute below it.
        let scene =
            Picture { width: 1400, height: 1309, pixels: vec![[120, 90, 80, 0]; 1400 * 1309] };
        let word =
            |text: &str, y| Word { text: text.into(), x: 560.0, y, width: 200.0, height: 20.0 };
        assert!(ritual(&scene, &[word("FAVOURS", 100.0)], &icons, &[]).is_none());
        let words = [word("FAVOURS", 100.0), word("TRIBUTE", 190.0)];
        assert!(ritual(&scene, &words, &icons, &[]).is_some_and(|found| found.items.is_empty()));
    }
}
