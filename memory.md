# Project memory

Decisions and findings that the code alone does not explain. Update this when one changes.

## Goal

PoE2 Lens, a Path of Exile 2 overlay in Rust: fast, clean, responsive, and light on resources.

| Feature | State |
|---|---|
| Price check, including runes, expedition items and omens | Done, one hovered item at a time |
| Price of a whole ritual window at once | Done for everything that stacks and for uniques, with the price-check key while the mouse is off items; magic and rare equipment must be hovered |
| Session tracker: time in map | Done |
| Session tracker: XP and gold per hour, and per map | Done, by reading the screen |
| Stash tracker | Done by reading the screen, but switched off by the owner on 2026-12-30 until GGG releases a stash API for Path of Exile 2. `stash::ON` in `src/stash.rs` brings back everything, profit included |
| League tab (castles) and XP penalty | Done |
| Separate movable windows, pinned tracker, dashboard | Done |
| Leveling guide that follows the zones | Done, never tried in the real game |
| Maps page: every map across sessions, averages, deaths | Done |
| Market page: rate, favourites, rising and falling, search | Done |
| Profit per map, session history, deadly waystone mods, price trends, settings | Done |

## Official API (checked 2026-12-30, https://www.pathofexile.com/developer/docs)

- The account stash API is "PoE1 only".
- XP needs the character API, which needs a registered app. GGG is "currently unable to process new applications".
- The docs do not mention gold for characters.
- Overlay rules: read the screen or clipboard at most once per key press, and tell the user what is done with it. Macros do one action per key press.
- The trade site's API is **not** in these docs, and the docs say undocumented endpoints are off limits under the Terms of Use. Other price checkers use it too, but it is a known risk.
- poe.ninja asks desktop apps to go through their own server and to send contact details. The app's User-Agent holds a link to the GitHub project (approved by the owner). It still asks poe.ninja directly, so ask them about it.

## Decisions

- **UI:** eframe/egui with the OpenGL (`glow`) renderer. Windows are hidden, not redrawn, when unused, and have no animations.
- **Windows:** the main window is the dashboard. The windows over the game are deferred egui viewports, created hidden at startup. Only the hotkey thread in `src/overlay.rs` shows, hides and places them, because egui's own commands would take focus from the game or drop the no-focus style. The set of windows follows PoE Overlay II at the owner's request.
- **Look:** the game's own windows are the model for the shapes: bevelled gold frames with gem corners, a name plate in the item's rarity colour, sunken panels, centred item text. Ours alone are the pointed arches for navigation, the red gems, and the colours: aubergine cloth with a faint woven lily (`damask`), old gold, wine-red title plates. The owner found the grey, cracked stone before it cheap and asked for "royal and premium", so wear is strong on small metal only and faint on frames, rows and buttons. The owner found a near copy of poeoverlay.com too similar, and a flat slate version too plain; stay between the two, and avoid flat fills: every element gets light, shade, a shadow and wear (`worn`, made at start-up); clean surfaces were rejected too. Buttons follow the game's: a dark slab lit from below (crimson for the main action, purple for the rest) in a notched bronze frame, and a round red close button. Everything is drawn in `src/theme.rs`, the weave and grain included; never copy artwork from the game or that site.
- **Dashboard by itself:** the hotkey thread looks every 2 seconds, only while the game runs, whether its window is gone or there was no input for 5 minutes (keyboard, mouse and controllers). It never takes focus from the game.
- **Second monitor mode:** the dashboard takes the place of all windows over the game, the tracker included (`second_screen` and `present` in `overlay.rs`). With one monitor the setting does nothing. The idle opening is off in this mode.
- **Stash value over time:** `stash-worth.json` keeps the last total of each local day per league, in divine. `stash.json` keeps single readings for one day only.
- **PlayStation controllers:** `playstation.rs` reads DualShock 4 and DualSense reports (cable and Bluetooth) from Windows directly, on its own thread, listening only and without locking the game out. Button symbols are drawn in `theme::button_icon`. Never tried with a real controller.
- **Controller:** Xbox ones are read through XInput every 33 ms, only while one is connected and the game or the dashboard is in front. XInput cannot hide presses from the game, hence the held button. The price check still sends Ctrl+C, and whether the game copies the item selected with a controller is not known; reading the screen sends nothing. The game itself switches between controller and mouse since 1.0.
- **Fonts:** Alegreya SC for titles and Alegreya for text (Open Font License, `assets/`), chosen for being close to the game's lettering; blackletter (Grenze) looked wrong to the owner, and Marcellus is what makes the PoE Overlay look. Saved at fixed weights, Latin and Cyrillic only. The full-height, fixed-width digits were made the default, because egui cannot switch them on and timers would jitter.
- **Prices:** anything the currency exchange trades is priced from poe.ninja, everything else from trade listings.
- **Sessions** start with the first map and end when the game closes (owner's request, 2026-12-30). "Start new session" outside a map waits for the next one.
- **Session time:** read from `Client.txt` once a second, only while the tracker or a session page is on screen, and by the leveling guide. Going back into the same map (same area and seed) continues its timer.
- **Leveling guide** (owner's request, after XileHUD, whose GPL code and data must not be used): `assets/guide.json` is made from domistae/poe2-leveling, with zone ids from Lailloken/Exile-UI, both MIT. League-only steps were left out. The zone comes from "Generating level" lines in `Client.txt`, looked at every 2 seconds while the game is in front. Zones come up more than once, so `Guide::enter` only moves on to the next stop or to a zone not seen before; otherwise it shows the earlier visit. The guide's text was not checked against the game.
- **Maps page** (owner's request, after PoE Overlay II): `maps.json` keeps each area by id and seed. The session tells the same visits again and again, so `Maps::merge` must stay repeatable; `settle` marks what earlier sessions read. Averages count areas named "Map" plus a capital letter, with a minute in them. Nine map times from the owner's log were the same to the second as in PoE Overlay II. Deaths are kept for the chosen character only, and no names are saved.
- **Hidden windows draw themselves** at the start and when events arrive. Anything that loads by itself must ask `Hotkeys::is_shown` first.
- **Market page** (owner's request, after PoE Overlay II): on the dashboard, because the windows over the game cannot have a search box. Items with under 100 divine traded are left out of rising and falling (`MIN_TRADED` in `src/market.rs`), or single sales fill the lists: +275% for an item with 1 divine traded. The number is a first guess. It loads only while the dashboard is on screen.
- **Market pictures** come from poe.ninja, whose price answers hold an address for every item. The trade site's own list lacks the lineage support gems (605 of 694 items). Each is downloaded once, when its row is first on screen, into `icons`.
- **Adding a window:** put it last in `Window::ALL`. Saved places are a list in that order.
- **Focus:** the windows over the game never take focus from the game. This means it cannot have text fields, so everything is a click.
- **Hotkeys:** registered only while the game is in front, so they keep working in other apps. Ctrl+Alt+F is the default price key (owner's choice). Not D: the game still sees it and walks right with WASD, which closes the ritual window (tried with Ctrl+D and Ctrl+Alt+D). Not Ctrl+F, believed to be the game's stash search.
- **One key press, one action:** the hotkey sends a single Ctrl+C, the game's own item copy. Never automate more than that, and never read game memory.
- **No login:** the app never asks for the trade site's session cookie. "Open on trade site" covers searches that need a login.

## Screen reading

The official API offers none of this for PoE 2 (see above), so Ctrl+Shift+D (gold and XP) and Ctrl+Alt+F with the mouse off items (ritual window) take one picture of the game and `src/scan.rs` reads it. One press, one picture: never poll. The picture is not saved or sent anywhere.

- **The price window fits its content** (owner's wish: no scrolling). `page` measures it each frame, `Hotkeys::fit_price` resizes it. It opens cloaked and is revealed once drawn at its final size, because hidden windows are not laid out; space for the answer is kept while searching. Listings are dropped one by one while it is higher than the game.
- **The price window shows only the price check** (owner's wish): no doors to other windows and no Home. The Session window has those, and Ctrl+Shift+D opens it.
- **A click on the game closes the price window** (owner's wish). The hotkey thread looks at the mouse buttons only while that window is open, and never holds the click back.
- **Ritual prices have no key of their own** (owner's choice). GGG's rule: "Reading from the screen or clipboard may only be performed once per manual key press." So Ctrl+Alt+F looks at the screen only if the game copied nothing, and then the clipboard is not read. On an item in the ritual window it prices just that item, and adds it to the list and the squares if the prices are showing.
- **Prices on the ritual items** (owner's idea): `Window::Labels` covers the grid, lets clicks through and is cut down to the labels with a window region. The screen may not be polled to see whether the ritual window closed, so a click on the game, W/A/S/D/Space, Esc or taking another picture hides them.
- **Tracking by itself** (owner's request, after PoE Overlay II): GGG's rule is one reading per manual key press while the user is aware of it, so a timer or a map change must never trigger one. The player's own inventory key does (`Event::Inventory`), half a second after the press. That this counts is our reading of the rule, not GGG's word. Hence off by default, with the explanation next to the switch. Overwolf offers its apps gold and XP directly (`character_gold`, `character_exp`), which is probably how PoE Overlay II does it; this app cannot use that.
- Gold is only believed there if the title "Inventory" is on screen, because gold on the ground looks the same. Less gold than before was spent and counts for no map. Gains are divided by time in the maps since the last reading; under 10 seconds in a map is walking out.

- First tried in the real game on 2026-12-30, by a tester at 2560x1440: price checks worked, and the XP bar was found (not yet compared with the true value). Gold, ritual windows and stash tabs are still untried there. Built and measured on screenshots found online, at 720p, 990p and 1080p.
- **Stash tabs:** recognised by where their slots are. The right tab scored 1.00 on 5 screenshots, the best wrong one 0.54.
- **Slot labels:** the borrowed layout had six special essences wrong. Each filled slot is now also compared with the item pictures, and a clearly different item wins. Only Currency, Essence, Expedition, Abyss and most of Ritual were checked against a screenshot.
- **Counts:** compared with pictures of the game's digits, because Windows' text recognition misses single digits. All 33 counts checked against a hand-made list were right, "13.2K" included. The game rounds large counts itself.
- **Gold and the ritual title:** Windows' own text recognition (`Windows.Media.Ocr`), so nothing is bundled. In a picture of the whole screen it can place a word up to 60 pixels beside where it is, so the title is read a second time from the part around it before the grid is laid (same picture, no second look at the screen). Gold needs the inventory open.
- **XP:** the share of the bar that is filled. The level comes from "is now level" lines in the log.
- **Ritual items:** compared with the official item pictures, downloaded once (590 files, about 6 MB) into the app data folder. With all 590 pictures, a test on synthetic copies gave 551 right, 36 too close to call and 3 wrong. Close calls show the highest price with a "?".
- **Uniques in the ritual window:** poe.ninja's item overview (`NINJA_ITEMS`) has price, picture and, coded in the picture's address, size in squares. Two real screenshots: all 16 pieces recognised, right ones score 0.92 or more, wrong ones below 0.75, so the limit is 0.8. Runemastered and Runeforged versions share the picture; the price is of the version with most listings.
- **Badges:** ritual omens can have a round badge at the lower right and a gold frame, meaning unknown. `icon_features` leaves both areas out, or they are not recognised.
- **Darkened ritual items** (too expensive to buy) match in grey: at first they got the name of another omen: families of 3 to 5 (`VoodooOmens1` to `4`) are one drawing in several colours. Then a grey one was all of its family (`ALIKE`), which showed 7.80 div for a 34 ex omen; the shading does tell most apart, so now only those of its family that score nearly the same (`CLOSE`) are named, and one in colour is never compared in grey. All 16 were right on copies of the real pictures, in colour and grey.
- **Telling the ritual title from other text:** Windows read it as "FAVOURS." in that screenshot, and the word can be elsewhere on the screen. So punctuation is ignored, and the one with "Tribute" right below it wins, then the largest.
- **Sources:** slot positions are from saxe78/poe2pricer, digits from exalteye-poe2/exalt-eye and nokranger/poe-price-check, all MIT (licences in `assets/`). Xtendr/StashSession screenshots are GPL-3.0: they were used for local testing only and must not be added here.

## Profit, trends and totals

- **Profit** counts items, at current prices, so price changes are not taken for profit. A gain is shared equally between the maps run since that tab was last read.
- **poe.ninja trends** are against the currency an item trades for most, which moves as well. They are converted to divine orbs in `read_prices`.
- **DPS and defences** on the trade site are "as if at 20% quality": times 120 / (100 + quality). Checked against 16 listings. Leaving out corrupted items follows Exiled Exchange 2 (MIT, https://github.com/kvan7/Exiled-Exchange-2).

## Other sources

- **Wiki:** poe2wiki.net (poewiki.net is the first game). Both answer programs with a bot check, API included, so the app only opens pages in the browser. Do not work around the check; ask the wiki for access if its data is wanted inside the app.
- **XP penalty:** the game's files do not hold the formula. The one used is from https://exiledb.com/tools/experience, which measured the exponent 1.3 in this game. Whether the first game's extra cuts (area level above 70, character level from 95) apply is unknown, so the app shows a range there. At level 90 in a level 80 area that is 51% to 93%. Comparing real gains could settle it. Exiled Exchange 2 gives no safe zone to monsters below the player, which contradicts that page.
- `https://web.poecdn.com/api/endgame-castles/<league>`: the league's 100 castles with owner account, faction, strength and flags such as `UnderAttack`. Cached for about 4 minutes. Used by the League tab, and not in the official docs. Leagues without castles answer 404.

## Trade API findings (measured 2026-12-30, undocumented, may change)

- A search without login may cost at least 65 (accepted on 2026-12-30; 50 was the limit measured before). The app picks up to 50 for rares by itself, since more mods match hardly anything. Exact base 15, category 25, unique name 5, first use of the mod filters 10, each mod 5. So 6 mods with a category.
- An `explicit` mod filter also finds fractured, desecrated and crafted mods.
- Currency is not listed under instant buyout (`securable`), so it uses `available`.
- The bulk exchange endpoint needs a login (401).
- **What a price check selects** (`trade::select_defaults`): uniques by name plus runes, corruption bonuses ("Corruption Enhancement", group `enchant`) and sockets; if nothing matches, once more without those. Rares by value of the mod, then tier; damage per second already contains the runes. Plain bases by item level (82 unlocks everything, from memory, not checked), sockets, quality above 20% and corruption. Waystones by their three strongest bonuses against usual ones (`strength`).
- **Price fixers** (owner's wish): one listing per seller, and up to 3 listings below half of a group that agrees are marked as bait (`trade::baits`). The site's own `collapse` by account costs 15, too much next to mods.
- Test searches count towards the player's own limit (30 in 5 minutes): on 2026-12-30 probing used it up during play. Keep them to a handful.
- Search answers include their cost as `complexity`. Damage and defence filters cost 5 each, plus 5 with a category or 10 with an exact base.
- Fetching offers has its own limits, apart from searching: 12 per 4 s, 16 per 12 s, 50 per 5 min, 1000 per 6 h. Searching also has 300 per 6 h. All are per IP address, so the website and other price checkers count too.
- There is also a site-wide limit that answers 429 for every endpoint, without a policy header and with `Retry-After: 600`. In the first tester's log it struck after 15 searches and 15 fetches in about 2 minutes, half of what the published limits allow. The exact number is unknown, and that connection may have had other traffic. The app obeys `Retry-After`. Keep test scripts to a few requests per minute.
- Searches are limited to 5 per 10 s, 15 per 60 s and 30 per 5 min. Going over can block the IP for 30 minutes, so the app stops before the limit.

## Known gaps

- Some mods whose wording changes with the number ("Has 2 Charm Slots") are not matched to a trade stat.
- English game client only.
- A reading goes to the known tab of that kind it resembles most. The first time a second tab is read, the user has to say so with a click.
- Slots that take any item are not counted, and normal or quad tabs cannot be read.
- The log does not say which character is the player's, so they pick it once, and again after switching. Without a pick, XP per hour misses a level-up if the bar ends up fuller than at the last reading.

## Sharing and logs

- GitHub: `NahilSenapi/poe2-lens`, public since 2026-12-30. Releases there hold the exe and `licences.txt`, which `licences.ps1` builds from the libraries in the exe; it stops if one has no licence text.
- **Update check** asks GitHub for the latest release without a login. It needs the project to be public: GitHub answers 404 for a private one, and the app then says so. Never put a token in the exe. Releases marked as pre-release are not found.
- **Log:** `%APPDATA%\poe2-lens\logs\poe2-lens.log`, up to 4 MB, plus one older file. Written by `src/log.rs`; crashes are caught there too, with module and offset for those outside Rust.
- **Never log:** character names, the Windows user name (the profile path is replaced), or copied text that is not an item (its length only). The About page and README promise this, so change them together.
- **Source paths** in the exe held the Windows user name. `release.ps1` removes it, a plain `cargo build` does not: only share exes made by the script.
- Commits use the owner's GitHub noreply address, not their e-mail.

## Tooling

- `cargo fmt`, `cargo clippy`, `cargo test`, `cargo audit`: all run by `./release.ps1 staging`
- rust-analyzer, plus the `rust-analyzer-lsp` Claude Code plugin (enabled in `.claude/settings.json`)
- `staging/` holds the build being tried out; `production/` holds released builds

## Performance and safety (checked 2026-12-30)

- `.cargo/config.toml` links the C runtime in and makes Windows load DLLs from System32 only. Tested by putting DLLs next to the exe: before, six of seven were loaded or stopped the app; now none.
- No leak in 40 screen readings: about 60 MB of private memory, handles and GDI objects stay level. CPU use while playing is under 1% of one core.
- No AVX2 or other processor-specific code: it made icon matching only 6% faster. The time was in `Picture::cut`, where `round()` is a function call; do not bring it back.
- `theme::row` skips drawing out of sight, so rows must not move the cursor by themselves (`new_child`, not a scope).
- Full LTO with one codegen unit: a release build takes about 3 minutes, for a 10% smaller exe.
- Runs on an AMD processor and graphics card (Ryzen 9 7900X, Radeon RX 7800 XT) according to a tester's log.

## Items the game does not copy

- Ctrl+C gave nothing on items in the Expedition stash tab (seen 2026-12-31). `scan::hovered` then takes the exchange item whose name is nearest to the mouse from the one picture of that key press.

## Class portrait

- Downloaded from poe2db.tw's picture server at run time, like item pictures; the artwork is the game's, so never put it in the repo. File names are the game's internal ones (`pictures::portrait`), checked 2026-12-31. The eight older classes have none before an ascendancy.
- The class comes from "NAME (Class) is now level N" in the game's log and is kept in the settings. After ascending, it changes at the next level.

## Icon

- Made with the user's Gemini on 2026-12-30 from a description of our own design, not from the game's artwork. The background was cut out and the small sizes sharpened.
- `assets/icon.ico` holds 16 to 256 pixels, `icon.png` is the 128 pixel one for the taskbar. After changing the `.ico`, run `rc /fo icon.res icon.rc` in `assets/`; `build.rs` links `icon.res` into the exe.
