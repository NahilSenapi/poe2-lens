//! Item pictures for the Market page and the portrait of the player's class, downloaded once and kept
//! in the app data folder.
use crate::trade;
use anyhow::{Context, bail};
use eframe::egui::{ColorImage, Context as Egui, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use std::{
    collections::HashMap,
    path::Path,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

/// Enough for a list row at the largest text size.
const SIDE: u32 = 48;
/// Only the middle of a portrait is shown, so this is more than its size on screen.
const PORTRAIT_SIDE: u32 = 400;
const PORTRAITS: &str = "https://cdn.poe2db.tw/image/Art/2DArt/BaseClassIllustrations/";

/// Where the picture of a class or ascendancy is. The older classes only have pictures of their
/// ascendancies.
pub fn portrait(class: &str) -> Option<String> {
    let file = match class {
        "Abyssal Lich" => "LichAbyssalAscendancy",
        "Acolyte of Chayula" => "AcolyteofChayulaAscendancy",
        "Amazon" => "AmazonAscendancy",
        "Assassin" => "ShadowAssassinAscendancy",
        "Blood Mage" => "BloodMageAscendancy",
        "Chronomancer" => "ChronomancerAscendancy",
        "Deadeye" => "DeadeyeAscendancy",
        "Disciple of Varashta" => "DiscipleoftheDjinnAscendancy",
        "Duelist" => "DuelistBaseIllustration",
        "Gemling Legionnaire" => "GemlingAscendancy",
        "Infernalist" => "InfernalistAscendancy",
        "Infiltrator" => "ShadowInfiltratorAscendancy",
        "Invoker" => "InvokerAscendancy",
        "Knight" => "KnightAscendancy",
        "Lich" => "LichAscendancy",
        "Marauder" => "MarauderBaseIllustration",
        "Martial Artist" => "MartialArtistIllustration",
        "Master at Arms" => "WeaponmasterAscendancy",
        "Oracle" => "OracleAscendancy",
        "Pathfinder" => "PathfinderAscendancy",
        "Ritualist" => "PrimalistAscendancy",
        "Shadow" => "ShadowBaseIllustration",
        "Shaman" => "ShamanAscendancy",
        "Smith of Kitava" => "SmithOfKitavaAscendancy",
        "Spirit Walker" => "WildspeakerAscendancy",
        "Stormweaver" => "StormcallerAscendancy",
        "Tactician" => "TacticianAscendancy",
        "Templar" => "TemplarBaseIllustration",
        "Titan" => "TitanAscendancy",
        "Warbringer" => "WarbringerAscendancy",
        "Witchhunter" => "WitchhunterAscendancy",
        _ => return None,
    };
    Some(format!("{PORTRAITS}{file}.webp"))
}

pub struct Pictures {
    /// By address. `None` while loading, and if that failed.
    known: HashMap<String, Option<TextureHandle>>,
    wanted: Sender<String>,
    loaded: Receiver<(String, ColorImage)>,
}

impl Pictures {
    /// Loads on a thread of its own, or price checks would wait for pictures.
    pub fn new(ctx: Egui) -> Self {
        let (wanted, requests) = channel::<String>();
        let (tx, loaded) = channel();
        thread::spawn(move || {
            let agent = trade::agent();
            let mut waiting = Vec::new();
            while let Some(address) = newest(&mut waiting, &requests) {
                match load(&agent, &address) {
                    Ok(picture) => {
                        let _ = tx.send((address, picture));
                        ctx.request_repaint();
                    }
                    Err(error) => log!("item picture {address} failed: {error:#}"),
                }
            }
        });
        Self { known: HashMap::new(), wanted, loaded }
    }

    /// The picture at this address, once it is there. Asking for it starts loading it.
    pub fn get(&mut self, ctx: &Egui, address: &str) -> Option<&TextureHandle> {
        while let Ok((address, picture)) = self.loaded.try_recv() {
            let texture = ctx.load_texture(&address, picture, TextureOptions::LINEAR);
            self.known.insert(address, Some(texture));
        }
        if !self.known.contains_key(address) {
            self.known.insert(address.to_owned(), None);
            let _ = self.wanted.send(address.to_owned());
        }
        self.known[address].as_ref()
    }

    /// Lets those that failed be asked for again.
    pub fn retry(&mut self) {
        self.known.retain(|_, picture| picture.is_some());
    }
}

/// Waits for a request if there is none. `None` once the app closes.
fn newest(waiting: &mut Vec<String>, requests: &Receiver<String>) -> Option<String> {
    if waiting.is_empty() {
        waiting.push(requests.recv().ok()?);
    }
    // While the user types, each letter asks for other pictures. Only the last are still on screen.
    waiting.extend(requests.try_iter());
    waiting.pop()
}

fn load(agent: &ureq::Agent, address: &str) -> anyhow::Result<ColorImage> {
    let dir = crate::data_dir().context("Windows gave no folder for app data")?.join("icons");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(trade::icon_file(address));
    let side = if address.starts_with(PORTRAITS) { PORTRAIT_SIDE } else { SIDE };
    if let Some(picture) = saved(&file, side) {
        return Ok(picture);
    }
    let mut response = agent.get(address).call()?;
    if response.status() != 200 {
        bail!("error {}", response.status().as_u16());
    }
    let bytes = response.body_mut().read_to_vec()?;
    let picture = decode(&bytes, side)?;
    // Failing to save only means downloading again next time.
    let _ = std::fs::write(&file, bytes);
    Ok(picture)
}

fn saved(file: &Path, side: u32) -> Option<ColorImage> {
    decode(&std::fs::read(file).ok()?, side).ok()
}

fn decode(bytes: &[u8], side: u32) -> anyhow::Result<ColorImage> {
    // Scaled down here: the graphics card would leave out pixels.
    let picture =
        image::load_from_memory(bytes)?.resize(side, side, FilterType::Triangle).into_rgba8();
    let size = [picture.width() as usize, picture.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, picture.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_what_was_asked_for_last_first() {
        let (sender, requests) = channel();
        let mut waiting = Vec::new();
        for address in ["typed o", "typed or"] {
            sender.send(address.to_owned()).unwrap();
        }
        assert_eq!(newest(&mut waiting, &requests).unwrap(), "typed or");
        sender.send("typed orb".to_owned()).unwrap();
        assert_eq!(newest(&mut waiting, &requests).unwrap(), "typed orb");
        drop(sender);
        assert_eq!(newest(&mut waiting, &requests).unwrap(), "typed o");
        assert!(newest(&mut waiting, &requests).is_none());
    }

    #[test]
    fn finds_the_portrait_of_a_class() {
        let file = |class| portrait(class).map(|at| at.rsplit('/').next().unwrap().to_owned());
        assert_eq!(file("Knight").unwrap(), "KnightAscendancy.webp");
        assert_eq!(file("Blood Mage").unwrap(), "BloodMageAscendancy.webp");
        assert_eq!(file("Master at Arms").unwrap(), "WeaponmasterAscendancy.webp");
        assert_eq!(file("Duelist").unwrap(), "DuelistBaseIllustration.webp");
        assert_eq!(file("Warrior"), None);
        assert_eq!(file("../x"), None);
        assert_eq!(file(""), None);
    }

    #[test]
    fn reads_webp_and_keeps_the_shape() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let tall = image::RgbaImage::from_pixel(60, 120, image::Rgba([200, 100, 50, 255]));
        tall.write_to(&mut bytes, image::ImageFormat::WebP).unwrap();
        let picture = decode(bytes.get_ref(), SIDE).unwrap();
        assert_eq!(picture.resolution(), [24, 48]);
        assert_eq!(picture.pixels()[0].to_array(), [200, 100, 50, 255]);
        assert!(decode(b"<html>not found</html>", SIDE).is_err());
    }
}
