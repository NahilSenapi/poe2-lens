//! The leveling guide: what to do in each zone of the campaign, and which part the player is at.
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

const FILE: &str = "guide.json";

#[derive(Deserialize)]
pub struct Step {
    /// Names are between asterisks.
    pub text: String,
    /// Empty if there is none.
    pub reward: String,
    pub optional: bool,
}

/// One visit to a zone. The same zone can come up again later with other steps.
#[derive(Deserialize)]
pub struct Stop {
    /// The game's own ids of the zone and the small ones that belong to it.
    areas: Vec<String>,
    pub act: u8,
    pub name: String,
    /// Empty for towns.
    pub level: String,
    pub waypoint: bool,
    pub steps: Vec<Step>,
    /// Warnings start with "! ".
    pub tips: Vec<String>,
}

/// In the order of the campaign.
static STOPS: LazyLock<Vec<Stop>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/guide.json")).expect("bundled file is valid")
});

/// Campaign zones are called "G1_1" or "G3_town"; maps and hideouts are not.
pub fn in_campaign(area: &str) -> bool {
    matches!(area.as_bytes(), [b'G' | b'g', b'1'..=b'6', b'_', ..])
}

/// Where the player is in the guide.
// shortcut: one place for all characters, keep one per character if players level several at once
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Guide {
    furthest: usize,
    shown: usize,
    #[serde(skip)]
    area: String,
}

impl Guide {
    pub fn load() -> Self {
        crate::load_json(FILE)
    }

    pub fn save(&self) -> anyhow::Result<()> {
        crate::save_json(FILE, self)
    }

    pub fn stop(&self) -> &'static Stop {
        // The file can be edited by hand.
        &STOPS[self.shown.min(STOPS.len() - 1)]
    }

    /// Follows the player to a zone. False if they were there already.
    pub fn enter(&mut self, area: &str) -> bool {
        if area == self.area {
            return false;
        }
        area.clone_into(&mut self.area);
        let is_here = |i: &usize| STOPS[*i].areas.iter().any(|id| id.eq_ignore_ascii_case(area));
        if is_here(&0) {
            // A new character.
            self.furthest = 0;
        }
        let ahead = (self.furthest..STOPS.len()).find(is_here);
        let behind = (0..self.furthest.min(STOPS.len())).rev().find(is_here);
        match (ahead, behind) {
            // Back in a zone, or in town early, before the steps for the next visit are due.
            (Some(ahead), Some(behind)) if ahead > self.furthest + 1 => self.shown = behind,
            (Some(ahead), _) => (self.furthest, self.shown) = (ahead, ahead),
            (None, Some(behind)) => self.shown = behind,
            // A side area that the guide does not name.
            (None, None) => {}
        }
        true
    }

    /// The player corrects the guide.
    pub fn turn(&mut self, next: bool) {
        let to = if next { self.shown + 1 } else { self.shown.saturating_sub(1) };
        self.shown = to.min(STOPS.len() - 1);
        self.furthest = self.shown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_player() {
        let mut guide = Guide::default();
        let mut go = |area: &str| {
            guide.enter(area);
            let stop = guide.stop();
            (stop.name.as_str(), stop.steps[0].text.as_str())
        };
        assert_eq!(go("G1_1").0, "Riverbank");
        let first_town = go("G1_town");
        assert_eq!(go("G1_2").0, "Clearfell");
        assert_eq!(go("G1_3").0, "Clearfell");
        let grelwood = go("G1_4");
        // A look into town, too early for its next steps.
        assert_eq!(go("G1_town"), first_town);
        assert_eq!(go("G1_4"), grelwood);
        assert_eq!(go("G1_5").0, "The Red Vale");
        assert_ne!(go("G1_town"), first_town);
        assert_ne!(go("G1_4"), grelwood);
        // Not in the guide.
        assert_eq!(go("G1_10").0, "The Grelwood");
        // Skipped zones, then one of them after all.
        assert_eq!(go("G4_5_1").0, "Abandoned Prison");
        assert_eq!(go("G4_7").0, "Shrike Island");
        assert_eq!(go("G4_5_2").0, "Solitary Confinement");
        // A new character.
        assert_eq!(go("G1_1").0, "Riverbank");
        assert_eq!(go("G1_town"), first_town);

        guide.turn(true);
        guide.turn(true);
        guide.turn(false);
        assert_eq!(guide.stop().name, "Clearfell");
        guide.turn(false);
        guide.turn(false);
        guide.turn(false);
        assert_eq!(guide.stop().name, "Riverbank");
        guide.shown = usize::MAX;
        assert_eq!(guide.stop().name, "Nexus of Nightmare");
    }

    #[test]
    fn knows_the_campaign() {
        assert!(STOPS.iter().flat_map(|stop| &stop.areas).all(|area| in_campaign(area)));
        assert!(!["", "G_Endgame_Town", "HideoutFelled", "MapBluff"].into_iter().any(in_campaign));
        let texts = STOPS.iter().flat_map(|s| s.steps.iter().map(|step| &step.text).chain(&s.tips));
        assert!(texts.into_iter().all(|text| text.matches('*').count() % 2 == 0));
    }
}
