# Maps page

Status: approved by the owner and built on 2026-12-30.

## Why

The app lists maps only for the current session; afterwards it keeps totals alone. The owner uses the Mapping page of PoE Overlay II and wants a lasting map history with averages here.

## Goals

- See every map played, across sessions: time, deaths, XP and gold.
- See how mapping goes on average, for today, the last 7 days, or all of it.

## Not included

- Filters by character or league. The game's log does not say which character is playing.
- XP and gold of maps played before this version: nobody read them from the screen.
- Profit, while the stash is off.
- Anything copied from PoE Overlay II's artwork or layout.

## Approaches

- **Save each map to a file, and fill gaps from the game's log (recommended).** Keeps gold and XP, survives a deleted game log, and picks up maps played while the app was closed.
- **Read everything from the game's log each time.** No file, but the log has no gold or XP, and the history is gone if the log is deleted.
- **Keep the maps inside `sessions.json`.** One file less, but maps played without the app belong to no session.

## The page

"Maps" is a new dashboard page after "Session". From top to bottom:

1. **Period:** Today, 7 days, All.
2. **Averages:** maps, maps per hour, time per map, deaths, XP per map, gold per map.
3. **All areas, newest first:** name, level, time, deaths, XP, gold. "~" marks amounts divided between maps, as on the Session page. "-" means it was not read.

## Rules

- **Listed:** every area the Session page lists now, except campaign zones.
- **Counted in the averages:** areas whose id in the game's log is "Map" followed by a capital letter, with at least one minute in them. Side areas, castles, trials and Hilda's Campsite are listed, not counted.
- **Maps per hour:** counted maps divided by the time from entering the first map to leaving the last one, without breaks of over 30 minutes between maps. Time in the hideout between maps counts.
- **Average XP and gold:** only over maps where they were read, and the page says how many those are.
- **Deaths:** "NAME has been slain" lines with the name of the chosen character, while in that area. Party members' deaths do not count. Without a chosen character the column shows "-" and the page says why.
- **XP as a number:** the share of the level times the XP that level takes, "+35.5M". Without a known level the Maps page shows "-", and the Session page the percentage as before. A level-up between two readings is counted across both levels. The Session page lists XP of each map the same way; XP per hour stays in percent.
- **Same map again:** the same area and seed continue the same row, after a restart of the game as well.

## Data

- `maps.json` in the app data folder: area id, seed, name, level, when it was entered first and left last, time, deaths, XP and gold with their "~".
- At the start, and when a session is stored, the game's log is read from the last saved map on. The first time this brings in what the log still holds.
- The XP needed for each level comes from the game's own files. https://exiledb.com/tools/experience (patch 1.0.1) and https://poe2db.tw/us/Experience list the same 100 numbers. They go into `src/session.rs`.

## Checked on the owner's log on 2026-12-30

The log covers 25 to 30 December: 225 areas, 67 of them maps, 65 of at least a minute. That gives 7:01 per map, 4.95 maps per hour and 1 death in a map, out of 13 deaths in all. All nine times that could be compared with PoE Overlay II were the same to the second.

Its averages differ (30 maps, 7:48, 3.81 per hour), probably because it counts other areas and a shorter history.

## Also in this change

The castle list loads when the app starts, and again while nobody looks at it, because hidden windows draw themselves too. It will load only while the League window or page is on screen.

## What changes in the code

- `src/session.rs`: deaths and dates for each run, the XP table, and the saved form of a map.
- `src/maps.rs`: new; the file, merging, periods and averages.
- `src/main.rs`: the page, when to save, XP as a number, and the castle fix.
- `README.md`, `memory.md`, `version.md`: part of 0.8.0, which is not released yet.

## Tests

- Deaths count for the chosen character only, and for the area they happened in.
- Reading the same log twice adds nothing, and does not lose XP or gold already saved.
- Averages: short visits and side areas left out, XP and gold only over maps with a reading, breaks left out of maps per hour, an empty period.
- XP as a number within one level, across a level-up, and at level 100.

## Known limits

- XP is read from the bar on the screen, so it is an estimate. At level 90 one percent of the bar is 1.6M.
- Nothing has yet confirmed the app's gold and XP readings against the game's own numbers.
- Deaths from the log before this version belong to the character chosen now. Those of other characters are not counted.
