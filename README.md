# PoE2 Lens

An overlay for Path of Exile 2 on Windows: price checks, ritual window prices, and a tracker for time in map, XP and gold per hour.

This is an early test version. It has not been tried in the real game yet, so expect things to go wrong, and please send your log when they do.

## Install

1. Download `poe2-lens-<version>.exe` from [Releases](https://github.com/NahilSenapi/poe2-lens/releases/latest). You need to be signed in to GitHub with an account that was invited.
2. Put it in any folder and start it. There is no installer.
3. Windows may say it protected your PC, because the file is not signed. If you got it from the page above, choose **More info**, then **Run anyway**.

Needs Windows 10 or 11, and the game in English. Set the game's display mode to **Windowed Fullscreen** or **Windowed**, or the windows cannot appear over it.

To update, quit the app and start the new file. Your settings and history stay.

## Use

| Press, in the game | What happens |
|---|---|
| Ctrl+D | Price of the item under the mouse |
| Ctrl+Shift+D | Reads the screen once: gold (with the inventory open), XP bar, and an open ritual window |
| Hold View + left stick | Price check with a controller |
| Hold View + right stick | Reads the screen with a controller |
| Hold View + LB | Closes the windows |

On PlayStation controllers, View is the Create or Share button and LB is L1. Hotkeys, sizes, opacity and second monitor mode are under **Settings**.

On first start, pick your league at the top left and your character in the Session page. XP per hour needs the character.

## Send a log

1. Open the app, go to **About** and choose **Open the log folder**.
2. Send `poe2-lens.log`, and `poe2-lens.old.log` if there is one, to the person who invited you.
3. Say about what time it went wrong, what you did, and what you expected. A screenshot helps a lot.

If the app does not start, the folder is `%APPDATA%\poe2-lens\logs`. Paste that into the address bar of File Explorer.

**In the log:** what the app did and when, errors and crashes, items you priced, what it read from the screen, your settings, and your Windows version, processor, graphics card and monitors.

**Not in the log:** chat, character names, your Windows user name, and anything else you copied (only its length). The app never sends the log by itself.

## Most useful to test

- Does Ctrl+D show a price, for different kinds of items?
- Are gold, XP and ritual items read correctly, at your resolution?
- Does the time in map start and stop when it should?
- Controllers, and AMD processors and graphics cards: none have been tried yet.

## What it does and does not do

It copies the item under the mouse or takes one picture of the game when you press a key, and it reads the game's log file. It does not read the game's memory or play for you. Prices come from the official trade site and poe.ninja. The trade site's search is not part of the official API, so using it is at your own risk.

This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## Build

Install [Rust](https://rustup.rs), then run `cargo build --release`. `./release.ps1 staging` also runs all checks and needs `cargo install cargo-audit`.
