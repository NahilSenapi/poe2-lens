//! What the user can change, kept in `settings.json`.
use crate::overlay::Places;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, VK_F1, VK_F4, VK_F11,
};

const FILE: &str = "settings.json";

/// Modifier keys on offer. Without one, only function keys are, or typing would trigger it.
pub const MODIFIERS: [(u32, &str); 5] = [
    (MOD_CONTROL, "Ctrl+"),
    (MOD_ALT, "Alt+"),
    (MOD_CONTROL | MOD_SHIFT, "Ctrl+Shift+"),
    (MOD_CONTROL | MOD_ALT, "Ctrl+Alt+"),
    (0, ""),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hotkey {
    pub modifiers: u32,
    /// Windows virtual key code.
    pub key: u16,
}

impl Hotkey {
    pub fn label(self) -> String {
        let modifiers = MODIFIERS.iter().find(|(m, _)| *m == self.modifiers).map_or("", |m| m.1);
        format!("{modifiers}{}", key_name(self.key))
    }
}

pub fn key_name(key: u16) -> String {
    if (VK_F1..=VK_F11).contains(&key) {
        format!("F{}", key - VK_F1 + 1)
    } else {
        char::from(key as u8).to_string()
    }
}

/// Leaves out C, which the app presses itself, and F4, which closes windows with Alt.
pub fn keys(modifiers: u32) -> impl Iterator<Item = u16> {
    let letters = (u16::from(b'A')..=u16::from(b'Z')).filter(|key| *key != u16::from(b'C'));
    letters.filter(move |_| modifiers != 0).chain((VK_F1..=VK_F11).filter(|key| *key != VK_F4))
}

/// Controller buttons as XInput numbers them, with their Xbox and PlayStation names. No button turns the shortcuts off.
pub const BUTTONS: [(u16, &str); 15] = [
    (0, "Off"),
    (0x0020, "View / Create"),
    (0x0010, "Menu / Options"),
    (0x0100, "LB / L1"),
    (0x0200, "RB / R1"),
    (0x0040, "Left stick"),
    (0x0080, "Right stick"),
    (0x0001, "D-pad up"),
    (0x0002, "D-pad down"),
    (0x0004, "D-pad left"),
    (0x0008, "D-pad right"),
    (0x1000, "A / Cross"),
    (0x2000, "B / Circle"),
    (0x4000, "X / Square"),
    (0x8000, "Y / Triangle"),
];

/// Whose names and symbols to show for the buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Controller {
    Xbox,
    PlayStation,
}

/// Both names while it is not known which controller the player has.
pub fn button_name(button: u16, controller: Option<Controller>) -> &'static str {
    let name = BUTTONS.iter().find(|(b, _)| *b == button).map_or("?", |b| b.1);
    match (controller, name.split_once(" / ")) {
        (Some(Controller::Xbox), Some((xbox, _))) => xbox,
        (Some(Controller::PlayStation), Some((_, playstation))) => playstation,
        _ => name,
    }
}

/// Controller shortcuts: `hold` is held while one of the others is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pad {
    pub hold: u16,
    pub check: u16,
    pub read: u16,
    pub close: u16,
}

impl Default for Pad {
    fn default() -> Self {
        Self { hold: 0x0020, check: 0x0040, read: 0x0080, close: 0x0100 }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Side {
    AwayFromCursor,
    Left,
    Right,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Prices the item under the cursor.
    pub check: Hotkey,
    /// Reads the screen.
    pub read: Hotkey,
    pub pad: Pad,
    /// Whether gold and XP are read each time the player opens the inventory.
    pub track: bool,
    /// The game's key for the inventory.
    pub inventory: u16,
    pub side: Side,
    /// 1.0 is normal size.
    pub size: f32,
    /// How solid the windows over the game are, in percent.
    pub opacity: u8,
    /// Waystone mods to warn about, with "#" for numbers.
    pub deadly: BTreeSet<String>,
    /// Names of the items to keep on the Market page.
    pub favourites: BTreeSet<String>,
    /// The name of the character being played, empty until chosen.
    pub character: String,
    /// That character's class or ascendancy, empty until the game's log names it.
    pub class: String,
    /// That character's level, 0 until known.
    pub level: u32,
    /// Whether the small tracker is shown during play.
    pub tracker: bool,
    /// Whether the leveling guide is shown in the campaign.
    pub guide: bool,
    /// Whether the dashboard opens when the player is idle or closes the game.
    pub dashboard: bool,
    /// Whether everything shows in the dashboard on another monitor, and nothing over the game.
    pub second_screen: bool,
    #[serde(deserialize_with = "places")]
    pub places: Places,
}

/// Older versions had fewer windows, and saved fewer places.
fn places<'de, D: Deserializer<'de>>(from: D) -> Result<Places, D::Error> {
    let saved = Vec::<Option<(i32, i32)>>::deserialize(from)?;
    let mut places = Places::default();
    places.iter_mut().zip(saved).for_each(|(place, saved)| *place = saved);
    Ok(places)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            check: Hotkey { modifiers: MOD_CONTROL | MOD_ALT, key: u16::from(b'F') },
            read: Hotkey { modifiers: MOD_CONTROL | MOD_SHIFT, key: u16::from(b'D') },
            pad: Pad::default(),
            track: false,
            inventory: u16::from(b'I'),
            side: Side::AwayFromCursor,
            size: 1.0,
            opacity: 100,
            deadly: BTreeSet::new(),
            favourites: BTreeSet::new(),
            character: String::new(),
            class: String::new(),
            level: 0,
            tracker: true,
            guide: true,
            dashboard: true,
            second_screen: false,
            places: Places::default(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut settings: Self = crate::load_json(FILE);
        // The file can be edited by hand.
        let usable = |hotkey: Hotkey| keys(hotkey.modifiers).any(|key| key == hotkey.key);
        if !usable(settings.check) || !usable(settings.read) || settings.check == settings.read {
            let standard = Self::default();
            (settings.check, settings.read) = (standard.check, standard.read);
        }
        if !keys(MOD_CONTROL).any(|key| key == settings.inventory) {
            settings.inventory = Self::default().inventory;
        }
        settings.size = if settings.size.is_finite() { settings.size.clamp(0.8, 1.5) } else { 1.0 };
        // Below this, nobody would find the windows again.
        settings.opacity = settings.opacity.clamp(40, 100);
        settings.level = settings.level.min(100);
        settings
    }

    pub fn save(&self) -> anyhow::Result<()> {
        crate::save_json(FILE, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_buttons_like_the_controller_does() {
        let names = |button| {
            [None, Some(Controller::Xbox), Some(Controller::PlayStation)]
                .map(|controller| button_name(button, controller))
        };
        assert_eq!(names(0x1000), ["A / Cross", "A", "Cross"]);
        assert_eq!(names(0x0040), ["Left stick"; 3]);
    }

    #[test]
    fn names_and_offers_hotkeys() {
        let settings = Settings::default();
        assert_eq!(settings.check.label(), "Ctrl+Alt+F");
        assert_eq!(settings.read.label(), "Ctrl+Shift+D");
        assert_eq!(Hotkey { modifiers: 0, key: VK_F11 }.label(), "F11");
        assert!(keys(0).all(|key| key_name(key).len() > 1));
        assert!(keys(MOD_CONTROL).all(|key| key_name(key) != "C"));
        // Settings saved by an older version lack the newer fields.
        let old: Settings = serde_json::from_str(r#"{"size":1.15}"#).unwrap();
        assert_eq!((old.size, old.check), (1.15, settings.check));
        assert!(old.favourites.is_empty());
        let old = r#"{"size":1.15,"places":[null,null,[5,6],null,[7,8]]}"#;
        let old: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(old.places, [None, None, Some((5, 6)), None, Some((7, 8)), None, None]);
        let saved = serde_json::to_string(&old).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap().places, old.places);
    }
}
