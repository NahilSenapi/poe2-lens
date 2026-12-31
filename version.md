# Versions

This project uses [Semantic Versioning](https://semver.org): MAJOR.MINOR.PATCH.

- **MAJOR**: a change that breaks how people use the app, such as a changed default hotkey
- **MINOR**: a new feature
- **PATCH**: a fix

While the version is 0.x, a MINOR release may also break things.
The version number lives in `Cargo.toml`. Add an entry here for each one; `release.ps1` checks for it.

## 0.10.2 (2026-12-31)

- Fixed: items that the game does not copy were only found if poe.ninja had a price for them. Now everything on the currency exchange is found, such as every level of Thaumaturgic Flux. Without a poe.ninja price, the listings of the trade site are shown
- Names that Windows misreads a little, such as those with "kh" in them, are recognised too
- Prices are larger and stand out more. For a stack, the price of the whole stack comes first, also for items that the game does not copy
- The icon in the system tray shows the version of the app when the mouse is on it

## 0.10.1 (2026-12-31)

- Fixed: some items, such as those in the Expedition stash tab, had no price because the game does not copy them. The app now reads the name of the item under the mouse from the screen, if it is sold on the currency exchange

## 0.10.0 (2026-12-31)

- The app has an icon in the system tray, next to the clock. Closing the window leaves the app there: click the icon to open it again, or right-click it to quit
- The Home page shows a portrait of your class or ascendancy next to your name. It appears once the game's log has named your class, which happens when you gain a level. Some classes have no portrait until you pick an ascendancy

## 0.9.0 (2026-12-31)

- The price-check key also prices the rewards of an expedition (Runeshape Combinations): a small window lists them from the highest to the lowest
- Fixed: grey omens in the ritual window often showed the price of a much dearer omen. Now the one that fits best is named, and "?" is only for those that really look the same
- Fixed: a mod in which the game hides an invisible character, such as the one for Expedition Logbooks on tablets, was left out of the search

## 0.8.0 (2026-12-30)

- Market page on the dashboard: the divine to exalted rate, your favourite items, what rose and fell most in 7 days, and a search over everything on the currency exchange
- Pictures of the items on the Market page
- Categories on the Market page, how much of each item is traded, and a small line of its price over the last 7 days
- Maps page on the dashboard: every map with time, deaths, XP and gold, kept across sessions, and averages for today, 7 days or all. It starts with the maps still in the game's log
- XP of a map is shown as a number instead of a share of the level
- The price-check key also prices an open ritual window, when the mouse is not on an item. Ctrl+Shift+D now reads only gold and XP
- The price window shows only the price check: no buttons for other pages, and the price-check key closes the Session and League windows
- Ritual prices show on the items themselves, in the corner of each square, and a small window lists them from the highest to the lowest. Unique items are recognised by their picture and get the price of their common version. Hover other equipment in the ritual window and press the key to add its price to both
- An omen the player cannot afford is drawn grey, and then looks like others of its family. It now shows the highest price it can have with a "?", and the list names all it can be
- The price-check key is Ctrl+Alt+F for new installs, because D also moves the character with WASD, which closes the ritual window. A key that was saved before stays as it is
- The price window is smaller: narrower, a slim top bar, the 5 cheapest listings, and its buttons in one row
- The price window is as high as what it shows, so nothing needs scrolling, and it appears at that size at once. If an item is too long for the screen, it shows fewer listings
- New look: deep aubergine cloth with a faint woven lily, brighter gold and wine-red title plates, instead of grey stone
- Price checks of unique items count what was added to them: runes, corruption bonuses and sockets. If nobody sells one like that, the price is without them, and the window says so
- Price checks of rare and magic items pick the better mods: high tiers first, and mods such as reduced attribute requirements last. Runes, corruption bonuses and sockets are added if there is room
- Up to six mods of a rare item can be searched at once, instead of three
- Price checks of plain bases count the sockets and a quality above 20%, take item level 82 as enough, and compare corrupted bases only with corrupted ones
- Waystones are compared by their three best bonuses, such as drop chance and pack size, instead of only by tier
- Fixed: omens with a badge in the ritual window were not recognised
- Fixed: rings, amulets and jewels in the ritual window could get the name and price of a rune or an omen, and some grey uniques were missed. Parts of a large item could show up as a rune or a ring of their own
- Tablets are compared by their uses left and their gold bonus too, which were ignored
- Listings far below a group of sellers who agree are greyed out as likely bait and do not count as the price. Each seller counts once
- Fixed: a corruption bonus was searched as one of the item's own mods
- Fixed: "Twice Corrupted" items showed too high damage and defences
- A click on the game closes the price window. The other windows stay until Esc
- Fixed: the endgame town counted as a map
- Fixed: the time in a map was lost when the game crashed or was closed in it
- Fixed: XP read before the level was known was left out of a map
- Fixed: an open ritual window was often not found, or taken to be where another text says "Favours"
- Fixed: ritual items could be missed or get the wrong name, because the place of the window's title was measured wrong
- Fixed: a ritual window that had just closed gave "119 more squares" instead of saying that there is nothing to price
- Fixed: one item picture that could not be loaded stopped all ritual prices
- Fixed: the leveling guide went back to old steps in town after a zone that only first characters need, and jumped ahead after a short look into a later zone
- Fixed: a window could open over another app just after leaving the game
- Fixed: the leveling guide could cover an open window
- The castles load only while they are on screen
- Hotkeys can use Ctrl+Alt, such as Ctrl+Alt+D for a price check. Choose it under Settings

## 0.7.0 (2026-12-30)

- A leveling guide for all six acts that turns to the zone you enter: what to do, what it gives, what is optional, and tips. It shows in a small window in campaign zones only, and as a page in the dashboard
- Back and Next correct it when it is at the wrong place. Turn it off under Settings, "Leveling guide in the zones of the campaign"

## 0.6.0 (2026-12-30)

- Gold and XP of each map, in the list of maps on the Session page
- They can be read without a hotkey: turn on "Track gold and XP of each map by itself" on the Session page or in Settings, and the app reads them once each time you press your inventory key. Off by default
- A session starts by itself when you enter the first map, and ends when you close the game. Time in the hideout before the first map no longer counts
- Gains between two readings go to the maps played in between; "~" marks those divided by time

## 0.5.2 (2026-12-30)

- Fixed: a price check could fail with "limit reached" although the search itself had worked
- Fixed: after a restart the app forgot how long the trade site asked it to wait, which could lead to a lockout of up to 30 minutes
- Checking the same item again within 5 minutes shows the same answer without using up another search
- Fixed: a window opened from another one could hang over the bottom of the screen
- The message about the limit is clearer, and says that the website and other price checkers count too

## 0.5.1 (2026-12-30)

- Fixed: "Open the log folder" did nothing on some PCs

## 0.5.0 (2026-12-30)

- The app is now called PoE2 Lens. Its files are in a new folder, `poe2-lens`, in the app data folder
- A new look in the style of the game's windows: stone, gold frames, name plates and red gems, with pointed arches and titles in small capitals
- Buttons in the manner of the game's: black slabs in a notched bronze frame, lit from below, and round red close buttons
- Worn metal and stone: pits, scratches and hairline cracks on frames, plates, buttons, panels and rows
- Price, Stash, Session and League are separate windows over the game; drag one by its top strip and it stays there
- The arches at the top of a window open and close the others
- Small tracker that stays on screen during play, with map time, XP and gold per hour, and the XP penalty
- Dashboard: a normal, resizable window with a side menu, all past sessions and every castle
- Home page on the dashboard: character, playtime, maps and profit of the last 14 days, a chart per day, the last session and the stash value
- The dashboard opens by itself when the game closes or after 5 minutes without input in the game, and goes away when the player is back; Settings can turn this off
- Second monitor mode, off by default: the dashboard moves to the monitor the game is not on and shows price checks and screen readings there, and nothing opens over the game
- The stash check is switched off until GGG offers an official way to read a stash: the Stash page and window, stash value, its chart and profit are hidden. Ctrl+Shift+D still reads gold, XP and the ritual window
- Chart of the stash's value over the whole league, one value per day the stash was read
- Controller: hold View and press the left stick for a price check, the right stick to read the screen or LB to close windows, and move the right stick to scroll; the buttons can be changed in Settings. On the dashboard the D-pad changes the page, the right stick scrolls and B closes. Works with Xbox controllers, DualShock 4 and DualSense, and shows each one's own button symbols
- Safer: the app loads Windows' own DLLs only, never one put next to it, and talks to websites over HTTPS only
- Lighter: a smaller file, no work for list rows that are out of sight, no hidden Stash window, and screen pictures cannot pile up while the network is slow
- Item pictures in the ritual window are recognised about twice as fast, on AMD and Intel processors alike
- Starts without the Visual C++ runtime installed
- Quick repeated price checks run only the newest search, which saves the trade site's limit
- An icon: a golden sun-faced orb wearing round glasses
- Setting for the opacity of the windows over the game, from 100% down to 50%. The dashboard stays solid
- About page: the version, a check for updates, and where the log file is
- Detailed log file for finding problems, crashes included. It leaves out character names, the Windows user name and copied text that is not an item, and is never sent by the app
- Fixed: the controller button menus in Settings overlapped at 130% size
- Closing the game ends the session, and time spent before a restart no longer counts as map time
- Closing the dashboard keeps the app running for the game; Quit in its menu stops it

## 0.4.0 (2026-12-30)

- League tab: castles held by each faction, and which are under attack
- XP penalty in the Session tab: how much of full XP the current map gives at your level
- Your level follows the game's log once you pick your character
- XP per hour no longer misses a level-up, or counts a party member's, once you pick your character

## 0.3.0 (2026-12-30)

- Profit per map: what the stash gained since the last reading, shared between the maps run in between
- Weapons are searched by damage per second, and armour can be searched by its total defences
- Past sessions are kept, with length, maps, XP and gold per hour, and profit
- Waystone mods can be marked as deadly; the app warns when a waystone has one
- 7 day price trends for everything priced by poe.ninja
- Settings: both hotkeys, panel side and size, and starting with Windows
- Several stash tabs of the same kind can be tracked, and a tab can be forgotten
- Ritual windows: also runes, essences, catalysts and everything else that stacks
- One click opens an item on the PoE 2 wiki, from a price check or any item list
- Fixed: six special essences in the essence tab were taken for other essences

## 0.2.0 (2026-12-30)

- Ctrl+Shift+D reads the screen once: the open stash tab, the ritual window, your gold and the XP bar
- Stash tab: value of each special stash tab at currency exchange prices, and the change over 24 hours
- Session tab: XP and gold gained and per hour, from two or more readings
- Ritual window: prices every omen and currency item in it at once

## 0.1.0 (2026-12-30)

First version.

- Ctrl+D over an item in Path of Exile 2 shows the cheapest matching trade listings
- Pick which mods to match, how close the rolls must be, and whether the exact base matters
- Open the same search on the trade site
- Runes, expedition items, omens and other currency show their currency exchange price from poe.ninja
- Session tab: time spent in each map, read from the game's log
- League choice is remembered
