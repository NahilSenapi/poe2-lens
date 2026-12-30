//! Finds the stash tab, the ritual window, gold and XP in one picture of the game.
//! Positions are for the English client; sizes scale with the height of the game window.
use crate::screen::{Picture, Word};
use serde::Deserialize;
use std::{ops::RangeInclusive, sync::LazyLock};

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

const RITUAL_COLUMNS: usize = 12;
const RITUAL_ROWS: usize = 10;
const RITUAL_CELL: f32 = 35.2 / 720.0;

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
            for (under, over) in pixel.iter_mut().zip([b, g, r]) {
                let (a, u, o) = (u32::from(a), u32::from(*under), u32::from(over));
                *under = ((o * a + u * (255 - a)) / 255) as u8;
            }
        }
        let picture = Picture { width: side, height: side, pixels };
        let (color, grey) = icon_features(&picture, 0.0, 0.0, side as f32);
        Self { names, color, grey }
    }
}

/// The open stash tab and how many of each item it holds.
/// `icons` may be empty; with them, a slot that shows another item than the layout says is caught.
pub fn stash(picture: &Picture, icons: &[Icon]) -> Option<(&'static str, Vec<(String, u32)>)> {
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
        let name = match identify(picture, x, y, slot.w * unit, icons) {
            Some(Match::Sure(icon, lead))
                if lead >= 0.05 && !icon.names.iter().any(|n| n == name) =>
            {
                &icon.names[0]
            }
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

pub enum Match<'a> {
    /// With its lead over the next best picture.
    Sure(&'a Icon, f32),
    Either(&'a Icon, &'a Icon),
}

/// Stackable items in the ritual window, or `None` if it is not open.
/// Equipment looks alike whatever it is worth, so it is left out. Also how many squares hold
/// something that is not among the items.
pub fn ritual<'a>(
    picture: &Picture,
    words: &[Word],
    icons: &'a [Icon],
) -> Option<(Vec<(Match<'a>, u32)>, usize)> {
    let title = ritual_title(words, picture.height)?;
    let cell = RITUAL_CELL * picture.height as f32;
    let (x, y) = title_center(picture, title);
    let left = x - cell * RITUAL_COLUMNS as f32 / 2.0;
    let top = y + cell * 2.16;
    let unit = picture.height as f32 / LAYOUT_HEIGHT;
    let (mut items, mut unknown) = (Vec::new(), 0);
    for row in 0..RITUAL_ROWS {
        for column in 0..RITUAL_COLUMNS {
            let (x, y) = (left + column as f32 * cell, top + row as f32 * cell);
            if is_dark(picture, x, y, cell) {
                continue;
            }
            if let Some(found) = identify(picture, x, y, cell, icons) {
                // Items the player cannot afford are drawn darker.
                items.push((found, count(picture, x, y, unit, 90.0).unwrap_or(1)));
            } else {
                unknown += 1;
            }
        }
    }
    crate::log!(
        "ritual: grid at {left:.0}, {top:.0}, cells of {cell:.1}; {} known, {unknown} not",
        items.len()
    );
    Some((items, unknown))
}

/// Skips empty cells quickly.
fn is_dark(picture: &Picture, x: f32, y: f32, size: f32) -> bool {
    let inside = picture.cut(x + size * 0.2, y + size * 0.2, size * 0.6, size * 0.6, 12, 12);
    inside.pixels.iter().all(|[b, g, r, _]| *b.max(g).max(r) < 70)
}

/// Windows may take part of the frame for a full stop.
fn is_favours(word: &Word) -> bool {
    word.text.trim_matches(|c: char| !c.is_alphanumeric()).eq_ignore_ascii_case("favours")
}

/// The ritual window's title. `height` is that of the screen.
pub fn ritual_title(words: &[Word], height: usize) -> Option<&Word> {
    let height = height as f32;
    let center = |word: &Word| (word.x + word.width / 2.0, word.y + word.height / 2.0);
    // The window shows the player's tribute right below its title.
    let has_tribute = |title: &Word| {
        words.iter().filter(|word| word.text.to_lowercase().contains("tribute")).any(|word| {
            let ((x, y), (left, top)) = (center(word), center(title));
            (x - left).abs() < 0.1 * height && (0.04..0.1).contains(&((y - top) / height))
        })
    };
    // Other text on the screen can have the word too, but smaller.
    let titles = words.iter().filter(|word| is_favours(word) && word.height > 0.011 * height);
    titles.max_by(|a, b| {
        has_tribute(a).cmp(&has_tribute(b)).then_with(|| a.height.total_cmp(&b.height))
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

fn identify<'a>(
    picture: &Picture,
    x: f32,
    y: f32,
    size: f32,
    icons: &'a [Icon],
) -> Option<Match<'a>> {
    if icons.len() < 2 {
        return None;
    }
    let mut scores = vec![(-1.0f32, -1.0f32); icons.len()];
    for scale in [0.94, 1.0] {
        for dx in [-0.04, 0.0, 0.04] {
            for dy in [-0.04, 0.0, 0.04] {
                let margin = (1.0 - scale) / 2.0;
                let (left, top) = (x + (dx + margin) * size, y + (dy + margin) * size);
                let (color, grey) = icon_features(picture, left, top, size * scale);
                for (icon, best) in icons.iter().zip(&mut scores) {
                    best.0 = best.0.max(dot(&color, &icon.color));
                    best.1 = best.1.max(dot(&grey, &icon.grey));
                }
            }
        }
    }
    // Colour tells more items apart; those the player cannot afford have none.
    let ranked = [best_two(scores.iter().map(|s| s.0)), best_two(scores.iter().map(|s| s.1))];
    for ((first, score), (_, next)) in ranked {
        let lead = score - next;
        if (score >= 0.8 && lead >= 0.01) || (score >= 0.7 && lead >= 0.15) {
            return Some(Match::Sure(&icons[first], lead));
        }
        if score >= 0.85 {
            let ((a, _), (b, _)) = ranked[0];
            return Some(Match::Either(&icons[a], &icons[b]));
        }
    }
    None
}

/// Index and score of the best and the second best.
fn best_two(scores: impl Iterator<Item = f32>) -> ((usize, f32), (usize, f32)) {
    let (mut best, mut second) = ((0, -1.0), (0, -1.0));
    for (i, score) in scores.enumerate() {
        if score > best.1 {
            (second, best) = (best, (i, score));
        } else if score > second.1 {
            second = (i, score);
        }
    }
    (best, second)
}

/// What icons are compared by, in colour and in grey. Leaves out the corner with the count.
fn icon_features(picture: &Picture, x: f32, y: f32, size: f32) -> (Vec<f32>, Vec<f32>) {
    // Averaging 4x4 samples keeps large icons from being reduced to scattered pixels.
    let fine = picture.cut(x, y, size, size, ICON * 4, ICON * 4);
    let (mut color, mut grey) =
        (Vec::with_capacity(ICON * ICON * 3), Vec::with_capacity(ICON * ICON));
    for row in 0..ICON {
        for column in 0..ICON {
            if row < 9 && column < 13 {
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
        let (found, unknown) = ritual(&picture, &[title], &icons).unwrap();
        // The third one is like none of the pictures.
        assert_eq!(unknown, 1);
        let names: Vec<_> = found
            .iter()
            .map(|(found, _)| match found {
                Match::Sure(icon, _) => icon.names[0].clone(),
                Match::Either(a, b) => format!("{}/{}", a.names[0], b.names[0]),
            })
            .collect();
        assert_eq!(names, ["1", "2"]);
        // Two pictures that cannot be told apart.
        let mut icons = icons;
        icons.push(Icon::new(vec!["twin".into()], &art(1), 64, 64));
        let (found, _) = ritual(
            &picture,
            &[Word { text: "FAVOURS".into(), x: 560.0, y: 100.0, width: 200.0, height: 20.0 }],
            &icons,
        )
        .unwrap();
        assert!(matches!(found[0].0, Match::Either(..)) && matches!(found[1].0, Match::Sure(..)));
        assert!(ritual(&picture, &[], &icons).is_none());
    }
}
