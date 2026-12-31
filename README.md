# PoE2 Lens

An overlay for Path of Exile 2 on Windows: price checks, ritual window prices, a tracker for time in map, XP and gold per hour, and a leveling guide.

This is an early test version. It has only been tried briefly in the real game, so expect things to go wrong, and please send your log when they do.

## Install

1. Download `poe2-lens-<version>.exe` from [Releases](https://github.com/NahilSenapi/poe2-lens/releases/latest).
2. Put it in any folder and start it. There is no installer.
3. Windows may say it protected your PC, because the file is not signed. If you got it from the page above, choose **More info**, then **Run anyway**.

Needs Windows 10 or 11, and the game in English. Set the game's display mode to **Windowed Fullscreen** or **Windowed**, or the windows cannot appear over it.

Closing the window keeps the app in the system tray, next to the clock (Windows may hide the icon behind the small arrow there). Click the icon to open the app again, or right-click it to quit.

To update, quit the app and start the new file. Your settings and history stay.

## Use

| Press, in the game | What happens |
|---|---|
| Ctrl+Alt+F | Price of the item under the mouse. With the mouse off items, prices on the omens, currency and unique items in an open ritual window. Hover other equipment there and press it again to add its price. It also lists the prices of an expedition's rewards (Runeshape Combinations) |
| Click on the game | Closes the price window |
| Ctrl+Shift+D | Reads the screen once: gold (with the inventory open) and XP bar |
| Hold View + left stick | Price check with a controller |
| Hold View + right stick | Reads the screen with a controller |
| Hold View + LB | Closes the windows |

On PlayStation controllers, View is the Create or Share button and LB is L1. Hotkeys, sizes, opacity and second monitor mode are under **Settings**.

**Gold and XP of each map:** on the Session page, turn on **Track gold and XP of each map by itself**. Each time you press your inventory key, the app takes one picture of the game, reads your gold and XP, and throws the picture away. Open your inventory once per map, before you leave it, for exact numbers. Not available with a controller yet; use the shortcut above.

**Market:** a page on the dashboard with the divine to exalted rate, what rose and fell most in 7 days, every item by category, and a search over everything on the currency exchange. The lists show the price, how much is traded, and a small line of the last 7 days; hover a row for the change after each day. Click the gem next to an item to keep it under Favourites. Prices are from poe.ninja, up to an hour old.

**Maps:** a page on the dashboard with every map you played, your deaths, and averages. Time and deaths come from the game's log file, so maps played without the app show up as well, but without XP and gold. Pick your character on the Session page to count deaths.

**Leveling guide:** in the campaign, a small window shows what to do in the zone you are in, and turns when you enter another. It knows the zone from the game's log file. Back and Next correct it. Drag it anywhere, or turn it off under Settings. It keeps one place for all your characters, and starts over when one enters the first zone.

On first start, pick your league at the top left and your character in the Session page. XP per hour needs the character.

## Send a log

1. Open the app, go to **About** and choose **Open the log folder**.
2. Send `poe2-lens.log`, and `poe2-lens.old.log` if there is one, to the person who gave you the app.
3. Say about what time it went wrong, what you did, and what you expected. A screenshot helps a lot.

If the app does not start, the folder is `%APPDATA%\poe2-lens\logs`. Paste that into the address bar of File Explorer.

**In the log:** what the app did and when, errors and crashes, items you priced, what it read from the screen, your settings, and your Windows version, processor, graphics card and monitors.

Send the log privately rather than posting it in public.

**Not in the log:** chat, character names, your Windows user name, and anything else you copied (only its length). The app never sends the log by itself.

## Most useful to test

- Does Ctrl+Alt+F show a price, for different kinds of items?
- Does Ctrl+Alt+F with the mouse off items put prices on the items of an open ritual window?
- Are gold, XP and ritual items read correctly, at your resolution?
- Does the time in map start and stop when it should?
- Does the leveling guide turn to the right zone, and are its steps right?
- Controllers: none have been tried yet.

## What it does and does not do

It copies the item under the mouse or takes one picture of the game when you press a key (your inventory key too, if you turn on tracking), and it reads the game's log file. It does not read the game's memory or play for you. Prices come from the official trade site and poe.ninja, and the portrait of your class on the Home page from poe2db.tw. The trade site's search is not part of the official API, so using it is at your own risk.

This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## Build

Install [Rust](https://rustup.rs), then run `cargo build --release`. `./release.ps1 staging` also runs all checks and needs `cargo install cargo-audit`.
