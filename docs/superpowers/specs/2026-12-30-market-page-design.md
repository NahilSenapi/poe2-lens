# Market page

Status: approved by the owner and built on 2026-12-30.

## Why

The app already downloads about 690 currency exchange prices with 7-day trends, but shows them only for the one item being checked. The owner saw favourites and price movers in PoE Overlay II and wants them here.

## Goals

- See the divine to exalted rate, chosen favourites, and what rises and falls, at a glance.
- Look up any item on the currency exchange by name, without having it in the game.

## Not included

- Equipment and uniques: they are not on the currency exchange.
- Price alerts, charts per item, and a window over the game.
- Anything copied from PoE Overlay II's artwork or layout. The page uses the parts in `src/theme.rs`.

## Approaches

- **A page on the dashboard (chosen by the owner).** Can have a search box, and keeps the game's screen clear.
- **A window over the game.** Quicker to reach, but those windows never take focus, so nothing can be typed in them.

## The page

"Market" is a new dashboard page after "Price check". From top to bottom:

1. **Rate:** "1 divine = 344 exalted", and how long ago the prices were loaded.
2. **Search box.** While it holds text, the lists below give way to the items whose name contains it, in any case, most valuable first.
3. **Favourites**, most valuable first. Without any: "Search for an item and click its gem to keep it here."
4. **Rising and falling**, side by side, five items each.

Each row shows a gem that adds or removes the favourite, the name, the price and the 7-day trend. A click on the name opens the wiki, as on the Stash page.

## Behaviour

- **Trend:** the one the app has now, in percent over 7 days, against the divine orb.
- **Rarely traded items** are left out of rising and falling: poe.ninja's `volumePrimaryValue`, converted to divine, must be at least 100. On 2026-12-30 that dropped Yaomac's Orb of Sacrifice (+275%, 1.1 divine traded) and Omen of Chaotic Rarity (+175%, 28 divine), and kept Omen of the Hunt (+302%, 1,126 divine). Search and favourites still show them.
- **Loading:** the first time the page is opened, again when the league changes, and when the prices are over an hour old while the page is on screen. Nothing is loaded while the dashboard is hidden. Price checks and this page share the same prices, so neither loads them twice.
- **Errors:** the message and a "Try again" button, as on the League page. Prices loaded before stay on screen.
- **A favourite without a price** in this league stays in the list and shows "No price", so it is not lost.
- **Favourites** are kept by name in `settings.json`, for all leagues. Older settings files keep working.
- **Controller:** the page is part of the D-pad's page list like the others. Searching needs a keyboard.

## What changes in the code

- `src/trade.rs`: `Quote` also keeps the traded value; `read_prices` fills it.
- `src/main.rs`: the page, a request and an event for the prices, and when to ask for them.
- `src/settings.rs`: `favourites`.
- `README.md`, `memory.md`, `version.md`: part of 0.8.0, which is not released yet.

## Added later: pictures

The owner asked for item pictures after trying the page. They come from poe.ninja, whose price answers name one for every item.

## Added later: categories, traded value and history

Asked for by the owner after a look at PoE Overlay II's market page.

- **Categories:** one row of buttons below the search box, "Overview" first. Overview is the page as described above. A category lists all its items, most valuable first, and the search then looks only within it. Empty ones are left out.
- **Traded:** the value described under "Behaviour", in divine orbs. Not called "24 hours", because poe.ninja does not say so.
- **7 days:** the percentage, and a small line of the price against the divine orb after each day. Hovering a row lists the numbers. Changes under 10 points do not fill the line's height, so that small ones look small.
- Rising and falling have half the page each, so they keep the short form.
- poe.ninja's daily values are against the currency an item trades for most. Each is multiplied by what that currency did on the same day.

## Tests

- `read_prices` reads the traded value and converts it to divine.
- Rising and falling: order, five at most, rarely traded items and items without a trend left out, no item in both.
- Search: any case, part of a name, most valuable first.
- Settings saved without favourites still load.

## Known limits

- Prices are up to an hour old, because poe.ninja refreshes them about that often.
- poe.ninja does not say here over what time the traded value is counted, so 100 is a starting value to adjust after use.
- `memory.md` notes that poe.ninja asks desktop apps to go through their own server. This page adds a load of 15 small requests, at most once an hour while it is open.
