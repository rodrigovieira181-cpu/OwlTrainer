//! OwlTrainer 0.4 data: preview photos, vehicle ratings, weapon stats and
//! the informative radio / weapon-component libraries.
//!
//! Sources, archived locally by Rodrigo and credited in About/notices:
//! vehicle and weapon preview renders from GTADB (gtadb.net) and GTA Wiki
//! (gta.fandom.com) contributors; ratings/stats/components/radio data from
//! GTADB and GTA Wiki. Game data and images are Rockstar's; gtadb.net
//! declares no reuse licence, Fandom text is CC BY-SA and its game images
//! are fair use. Name-matched entries are probable, not hash-confirmed,
//! exactly as recorded in the archive manifests. Missing fields stay
//! missing: nothing here invents a value.

use std::collections::HashMap;
use std::sync::OnceLock;

#[path = "owl04_photos.rs"]
mod photos_index;

static PHOTO_BLOB: &[u8] = include_bytes!("../assets/photos.bin");

fn photo_bytes(key: &str) -> Option<&'static [u8]> {
    photos_index::PHOTOS
        .binary_search_by(|(k, _, _)| (*k).cmp(key))
        .ok()
        .map(|i| {
            let (_, off, len) = photos_index::PHOTOS[i];
            &PHOTO_BLOB[off as usize..(off + len) as usize]
        })
}

/// Vehicle photo by catalog hash. The index key is the internal model name;
/// the catalog hash is model_id(model), verified against all 327 catalog
/// entries when the assets were generated.
pub(crate) fn vehicle_photo(hash: u64) -> Option<crate::jpeg::Image> {
    static BY_HASH: OnceLock<HashMap<u64, &'static str>> = OnceLock::new();
    let map = BY_HASH.get_or_init(|| {
        photos_index::PHOTOS
            .iter()
            .filter(|(k, _, _)| !k.starts_with('W'))
            .map(|(k, _, _)| (crate::model_names::model_id(k), *k))
            .collect()
    });
    crate::jpeg::decode(photo_bytes(map.get(&hash)?)?)
}

pub(crate) fn has_vehicle_photo(hash: u64) -> bool {
    vehicle_model(hash).is_some()
}

pub(crate) fn has_weapon_photo(base: u32) -> bool {
    photo_bytes(&format!("W{base:08X}")).is_some()
}

/// Weapon photo by weapons.tsv base hash (probable, name-matched).
pub(crate) fn weapon_photo(base: u32) -> Option<crate::jpeg::Image> {
    crate::jpeg::decode(photo_bytes(&format!("W{base:08X}"))?)
}

pub(crate) fn vehicle_model(hash: u64) -> Option<&'static str> {
    static BY_HASH: OnceLock<HashMap<u64, &'static str>> = OnceLock::new();
    BY_HASH
        .get_or_init(|| {
            photos_index::PHOTOS
                .iter()
                .filter(|(k, _, _)| !k.starts_with('W'))
                .map(|(k, _, _)| (crate::model_names::model_id(k), *k))
                .collect()
        })
        .get(&hash)
        .copied()
}

/// GTADB native ratings (0-10) for a model: speed, acceleration, asphalt,
/// off-road, strength, plus whether the catalog match is only probable.
/// Absent stat = None, never filled in.
pub(crate) fn vehicle_ratings(model: &str) -> Option<([Option<f32>; 5], bool)> {
    static ROWS: OnceLock<HashMap<&'static str, ([Option<f32>; 5], bool)>> = OnceLock::new();
    ROWS.get_or_init(|| {
        include_str!("../assets/vehicle_ratings.txt")
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() != 7 {
                    return None;
                }
                let mut stats = [None; 5];
                for (i, s) in stats.iter_mut().enumerate() {
                    *s = f[i + 1].parse::<f32>().ok();
                }
                Some((f[0], (stats, f[6] == "1")))
            })
            .collect()
    })
    .get(model)
    .copied()
}

/// GTADB weapon ratings/specs by weapons.tsv base hash (probable match):
/// accuracy, damage, handling, range (0-10), magazine, caliber, fire mode.
/// Empty source fields stay empty.
pub(crate) struct WeaponStats {
    pub ratings: [Option<f32>; 4],
    pub magazine: &'static str,
    pub caliber: &'static str,
    pub fire_mode: &'static str,
}

pub(crate) fn weapon_stats(base: u32) -> Option<WeaponStats> {
    static ROWS: OnceLock<HashMap<u32, WeaponStats>> = OnceLock::new();
    let rows = ROWS.get_or_init(|| {
        include_str!("../assets/weapon_stats.txt")
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() != 8 {
                    return None;
                }
                let base = u32::from_str_radix(f[0], 16).ok()?;
                let mut ratings = [None; 4];
                for (i, s) in ratings.iter_mut().enumerate() {
                    *s = f[i + 1].parse::<f32>().ok();
                }
                Some((
                    base,
                    WeaponStats { ratings, magazine: f[5], caliber: f[6], fire_mode: f[7] },
                ))
            })
            .collect()
    });
    rows.get(&base).map(|s| WeaponStats {
        ratings: s.ratings,
        magazine: s.magazine,
        caliber: s.caliber,
        fire_mode: s.fire_mode,
    })
}

/// Informative grouped lines: station headers, then "    Artist - Title".
/// There is no track hash in any source, so these rows display only; they
/// never try to play anything.
pub(crate) fn radio_library() -> Vec<String> {
    include_str!("../assets/radio_library.txt").lines().map(str::to_string).collect()
}

/// Informative grouped lines: weapon headers, then "    Slot - Item (hash)".
/// Fitting components would need natives not proven on Tequila, so this is
/// display only.
pub(crate) fn weapon_components() -> Vec<String> {
    include_str!("../assets/weapon_components.txt").lines().map(str::to_string).collect()
}
